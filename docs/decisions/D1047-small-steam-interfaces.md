# D1047. M11: the small Steam interfaces: screenshots, app list, music, music remote, parental settings, video and timeline (amends D787, D1001, D1043)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The Steam bridge describes seven small interfaces, in nine versions, and
forwards every one of their 91 methods to the user's Linux client. Six of the
versions were known by their slot count alone (D1001): a game got an object
whose methods did nothing. Three are new: it got NULL. The user decided on
2026-12-22 to forward screenshots, the music remote and the timeline too
(`docs/steam-bridge-plan.md` §10, Q17 to Q19). This is slice S9.

| version | slots | before | note |
|---|---:|---|---|
| STEAMSCREENSHOTS_INTERFACE_VERSION003 | 9 | slot count | two methods take file names |
| STEAMAPPLIST_INTERFACE_VERSION001 | 5 | slot count | the client answers with constants |
| STEAMMUSIC_INTERFACE_VERSION001 | 9 | slot count | a float argument and a float return |
| STEAMMUSICREMOTE_INTERFACE_VERSION001 | 32 | slot count | the client answers false to all |
| STEAMPARENTALSETTINGS_INTERFACE_VERSION001 | 6 | slot count | |
| STEAMVIDEO_INTERFACE_V002 | 4 | slot count | |
| STEAMVIDEO_INTERFACE_V007 | 4 | NULL | V002's methods |
| STEAMTIMELINE_INTERFACE_V001 | 4 | NULL | the client maps it onto V004 |
| STEAMTIMELINE_INTERFACE_V004 | 18 | NULL | |

None is refused and none is unbridged. None is `social` (D1046): a screenshot
goes to the user's own library, a timeline event into the user's own recording,
and the music methods act on the user's own player.

## Sources

- **Names and slots:** the flat exports of the shipped `steam_api64.dll` copies.
  All tables agree, so does `lsteamclient`, and the Linux client's adapters have
  the same lengths. No method is overloaded.
- **Signatures:** Valve's reference for ISteamScreenshots, ISteamMusic,
  ISteamVideo and ISteamTimeline. The Timeline page describes V004.
- **No page** exists for ISteamAppList, ISteamMusicRemote and
  ISteamParentalSettings. Their flat exports only jump to the slot, so they show
  no width either. The widths are what `lsteamclient` (Proton 11.0, read for
  behaviour only) loads for each argument, and V001's Timeline widths too.

## What the client does (observed in its code)

- **AppList.** Both of Valve's clients, Linux and Windows, answer with
  constants: no apps, build 0, and -1 for a name or a folder, with a NUL in the
  folder's buffer. The bridge forwards the calls all the same, so the answer
  stays the client's.
- **MusicRemote.** Both clients answer false to all 32 methods and do nothing.
- **Screenshots.** `AddScreenshotToLibrary` and `AddVRScreenshotToLibrary` send
  the names to the Steam process inside the call. That process handles the
  files, so the names must be host paths that hold after the call. They are: the
  bridge gives the path of the game's own file, never a copy. When the file is
  opened is not shown. A NULL and an empty thumbnail reach Steam as the same
  empty name.
- **Timeline V001** runs V004's code: the state description is the tooltip, and
  `AddTimelineEvent` is a range event when its duration is above 0, else an
  instantaneous one.
- **Video V002 and V007** run the same code.

## Rules

- **A `path-out` method may return `i32`.** `GetAppInstallDir` of ISteamAppList
  does. A negative result is the client's own answer and stays, with the string
  the client left. D1043's rule for a `u32` would have turned -1 into the length
  of an empty path, 1. A positive result counts the DOS path and its NUL, as a
  `u32` does (inferred: no client gives one). A negative buffer size is no room.
- **An icon is a name**, in Steam or among the game's assets there, and is passed
  as it is. Only the two screenshot methods take files.
- **The guest's vtable area grows from 2048 to 2560 words.** 1640 are used after
  this slice; 920 are left. The plan's last slice needs about 2500. It grows
  once, now. No ABI depends on it, and `steam-abi`'s test has the same bound.

## Callbacks

Members from the reference; ids and Linux sizes from where the user's
`steamclient.so` posts each one or answers a call with it.

| id | struct | Windows | Linux |
|---:|---|---:|---:|
| 2301 | ScreenshotReady_t | 8 | 8 |
| 2302 | ScreenshotRequested_t | 1 | 1 |
| 4001 | PlaybackStatusHasChanged_t | 1 | 1 |
| 4002 | VolumeHasChanged_t | 4 | 4 |
| 4604 | BroadcastUploadStart_t | 1 | 1 |
| 4605 | BroadcastUploadStop_t | 4 | 4 |
| 4611 | GetVideoURLResult_t | 264 | 264 |
| 4624 | GetOPFSettingsResult_t | 8 | 8 |
| 5001 | SteamParentalSettingsChanged_t | 1 | 1 |
| 6001 | SteamTimelineGamePhaseRecordingExists_t | 88 | 88 |
| 6002 | SteamTimelineEventRecordingExists_t | 16 | 12 |

- **5001** has no reference page. That its one byte is an empty struct is
  inferred.
- **6001**'s page names the length of the phase id without its value. 64 is what
  the client copies, and the live result fits.
- **Left out:** ISteamAppList's 3901 and 3902, and ISteamMusicRemote's 4101 to
  4114. This client never posts them, and no page has their members. If another
  client does, they pass as it laid them out, logged once.

## Checks

- **Host tests:** each float argument and the float return by register class, junk
  in the upper bits of narrow arguments, both names of a screenshot, the negative
  length, all eleven layouts, every slot of the nine versions.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22), reads only:
  all 49 versions give an object, and six new lines pass.
  - The app list's counts agree, and Spacewar's name and folder have the client's
    answers. Before this slice they were 0.
  - Music, parental settings, broadcasting and the screenshot hook are read.
  - `GetOPFSettings` delivers 4624 for the app asked, in both Video versions.
  - The timeline's two questions, about a phase and an event that do not exist,
    deliver 6001 and 6002 in the Windows layout, "nothing recorded".
- **No game run.** None of the logs of the Ragnarök runs has a line for a refused
  Timeline V001 or Video V007, so the game does not ask for them.
- **Not exercised live:** every method that would add a screenshot, act on the
  player, register a remote or write to a timeline, and `GetVideoURL`.

**Amends.** D787's and D1001's lists of what is anonymous, and D1001's 2048 words.
D1043's `path-out`, which gains the `i32` return.

**Rules out.** Answering for the client where it answers with a constant. A
screenshot name that is a temporary copy.
