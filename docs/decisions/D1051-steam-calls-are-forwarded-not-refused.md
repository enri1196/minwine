# D1051. M11: the Steam bridge forwards every call for what it does: the workshop's writes, SetPersonaName, SetActiveBeta and the rest, and refuses only for a technical reason (amends D1037, D1046, D1049, D1050)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1052, D1053
- **Superseded by:** —

The Steam bridge forwards every call that a game can make, as Steam on Windows does.
The 157 methods that D1046 and D1049 refused go to the user's Linux client.
`refuse` stays for a technical reason alone: Valve deprecated the method, or it would
destroy client objects that the bridge still holds. This is slice S12b of
`docs/steam-bridge-plan.md`.

## The user's decision

The user decided this on 2026-12-22. It replaces the first answers to Q3, Q6, Q7 and
Q13 of the plan, as D1050 did for Q14.

- Windows blocks none of these calls. A game makes one because the player did
  something.
- Compatibility comes first, and minwine is no sandbox (D89).

| question | methods | versions | lines |
|---|---|---|---:|
| Q3 | `SetPersonaName` | SteamFriends015, 017 | 2 |
| Q6 | `MarkContentCorrupt` | Apps006, 008, 009 | 3 |
| Q6 | `SetActiveBeta` | Apps008, 009 | 2 |
| Q7 | `ClearAchievement`, `ResetAllStats` | UserStats011, 012, 013 | 6 |
| Q13 | making, changing, submitting and deleting an item, votes, favourites, dependencies | ISteamUGC 010, 015, 016, 020, 021 | 144 |

- **These calls are real.** They change the user's account, installation and published
  items, and some cannot be undone.
- **Still refused, 17 lines:** `GetISteamUnifiedMessages`, `TrackAppUsageEvent` and
  the `SteamAPI_CPostAPIResultInProcess` pair (`deprecated`), and
  `DestroyAllInterfaces` (`bridge-objects`, D1040).
- **Still unbridged:** `IsRunningUnderProton`, whose 0 is Windows' answer, and
  `ServerFriends`, which waits for a conversion (S17).
- **Gone:** the tags `user-refused` and `ask-per-game`, and the conversion
  `refuse-handle`. A refused method answers 0 again (D787).
- **ISteamRemoteStorage's older workshop writes** (`PublishWorkshopFile`,
  `DeletePublishedFile` and others) are forwarded since D915 and stay so.

## The four file names

`SetItemContent` (a folder), `SetItemPreview`, `AddItemPreviewFile` and
`UpdateItemPreviewFile` take a file name of the game's. They are `path-in` (D1043): the
client gets the host path. NULL and an empty name stay as they are.

- **Observed in the Linux client's code:** it copies the name during the call, so the
  bridge's string need not outlive it. Steam stores the name with the update and
  does not open the file then.
- **Inferred:** Steam opens the files after `SubmitItemUpdate`, in its own process. So
  the name must still be good after the call. It is: `path-in` gives a real absolute
  host path, not a temporary one.
- A name without a host path answers false, uncalled, and is logged once without the
  name.

## Which of them are social

`social` (D1046) marks what other people can see or get. The first call is logged by its
name alone.

| marked | why |
|---|---|
| `SetPersonaName` | friends see the name |
| `CreateItem`, `SubmitItemUpdate`, `DeleteItem` | the item is on the workshop |
| `SetUserItemVote` | the item's page counts votes |
| `AddItemToFavorites`, `RemoveItemFromFavorites` | the item's page counts favourites |
| `AddDependency`, `RemoveDependency`, `AddAppDependency`, `RemoveAppDependency` | they change a published item at once |

- **`StartItemUpdate` and the methods that take its handle are not marked.** What they
  set stays with Steam until `SubmitItemUpdate`.
- **`MarkContentCorrupt` and `SetActiveBeta` are not marked.** They change the user's own
  installation.
- **`ClearAchievement` and `ResetAllStats` are not marked.** They change the user's own
  stats, as `SetAchievement` and `StoreStats` do, which are not marked either.

## SetPersonaName's result

The call answers with callback 347, which gets a layout: 8 bytes on both sides, two
`bool`s and an `EResult` at 4.

- **Observed in the Linux client's code:** the id, the size and the three members.
- **Not on Valve's reference page:** the method and the callback. The signature (one
  string, a call handle) is what `lsteamclient` (Proton 11.0, read for behaviour only)
  passes. The struct's name is minwine's.
- **Inferred:** the first `bool` means that the change succeeded, the second that the
  name changed on this machine.

## Sources

- **Signatures:** Valve's reference and D1049's reading of what it lacks. Every width
  was compared again with what `lsteamclient` loads; none was wrong.
- **What was read in the client:** `docs/m11-evidence/steam-layer/README.md`, "The calls
  that were refused".

## Checks

- **Host tests:** each of the 157 lines reaches the fake client at its Linux slot with
  its arguments, with junk in the upper bits; the four file names in every version, a
  folder, an empty name, NULL, an unmapped drive and a bad pointer; the log lines;
  callback 347.
- **The probe makes none of these calls.** Its checks `apps.refused` and `ugc.refused`
  made four of them to see them refused. They were removed before the first line was
  forwarded, and the probe's header lists the methods it must never call.
- **Live** (`cargo xtask steam-check` and `steam-check --bridge`, app 480, 2026-12-22):
  both pass, with every version and the probe's 43 checks. The log has no refused call
  and none that reaches other people.
- **Not exercised live:** every method that this decision forwards, and 347.

**Amends.** D1037, which kept account writes that are not multiplayer for the user's yes.
D1046's refusals and its refused `SetPersonaName`. D1049's refusals and its
`refuse-handle`. D1050, which left the refusals in other interfaces as they were.

**Rules out.** Refusing a call for what it does to the account, the installation or the
workshop. A setting that allows such calls per game. A probe that makes one.
