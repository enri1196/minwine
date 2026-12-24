# D1049. M11: ISteamUGC 010, 015, 016, 020 and 021, publishing refused with the API's own invalid handle, and call results in the size a game asks for (amends D787, D788, D1041, D1045)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1051, D1182
- **Superseded by:** —

The Steam bridge describes `STEAMUGC_INTERFACE_VERSION010`, `015`, `016`, `020`
and `021`, the Steam Workshop. Every slot is named and classed. Queries, item
state, subscriptions, downloads, playtime and the workshop agreement go to the
user's Linux client. Publishing, deleting, votes, favourites and dependencies are
refused until the user allows them for a game. Callbacks 3401 to 3418 and 3420
reach the game in the Windows layout. This is slice S11 of
`docs/steam-bridge-plan.md`.

| version | slots | forwarded | refused |
|---|---:|---:|---:|
| 010 | 74 | 48 | 26 |
| 015 | 84 | 56 | 28 |
| 016 | 86 | 58 | 28 |
| 020 | 94 | 63 | 31 |
| 021 | 99 | 68 | 31 |

## Forwarded and refused

The rule is the user's answer to Q13: subscribing and playtime are forwarded;
publishing, deleting, votes and favourites are asked per game. Dependencies are a
part of publishing an item, so they are with it.

- **A refused method** is `refuse` with the new tag `why=ask-per-game`, which the
  report counts as kept out. A test holds the tag to ISteamUGC.
- **There is no setting per game yet.** A game that needs one of these is a new
  question to the user, and the setting comes with the first yes.
- **Forwarded by this decision, not named in Q13:** `SetItemsDisabledLocally`,
  `SetSubscriptionsLoadOrder` and `MarkDownloadedItemAsUnused`. They change local
  state and do less than `UnsubscribeItem`, which is forwarded.
- **`ShowWorkshopEULA` and `GetWorkshopEULAStatus`** are forwarded: Steam shows the
  agreement and the user acts in it.
- **Nothing is `social`** (D1046). That word marks what a game sends to another
  person. Subscribing, downloading and playing an item changes the user's own
  account or disk and sends nobody a message.

### What a refused item update answers

`CreateItem`, `DeleteItem` and the other calls that return a call handle answer 0,
which is the API's "no call" (D1046). `StartItemUpdate` returns a handle too, but
its invalid value is `k_UGCUpdateHandleInvalid`, all ones, and 0 would look like a
good one. So a new conversion, `refuse-handle`, answers all ones. It is for
methods that return a `u64`; it is logged and counted as `refuse` is.

A game that starts an update then sees a failure at the first step it checks: the
handle is invalid, each `Set…`, `Add…` and `Remove…` call answers false, and
`SubmitItemUpdate` answers no call, as the reference says it does for an invalid
handle. The alternative was to forward the whole chain and refuse only
`SubmitItemUpdate`. That lets a game build an update for nothing, and leaves in the
client a handle that is never submitted.

## SteamUGCDetails_t has two sizes

| versions | Windows | Linux |
|---|---:|---:|
| 010, 015, 016 | 9776 | 9764 |
| 020, 021 | 9784 | 9772 |

- **Observed in both clients' code.** Each interface version has its own method,
  and the version alone decides how many bytes it writes. The versions up to 016
  fill a struct of today's size of their own and copy the older size to the game.
  020 and 021 write today's size.
- **The eight bytes at the end** are not on the reference page. The description
  calls them `undocumented` and copies them as one 64-bit number. What they mean
  is not known.
- **The bridge never writes past the game's struct:** each version's line names its
  own layout, and the write is of that size.

## An `out` struct comes back whatever the method returned

D1045 wrote nothing back after a `bool` that was false. Windows does not work like
that, in two cases read in its client's code:

- the versions of `GetQueryUGCResult` up to 016 copy the struct to the game always,
  zeros after a failure;
- `GetDownloadedLeaderboardEntry`, D1045's own method, copies the entry out of the
  answer before it returns the `bool`, whatever that is.

The Linux client does the same, so its bytes are the right answer. An `out` struct
now goes back whatever the method returned, but only when the client changed it.
What it leaves alone is not written.

## A call result has the size the game asks for

A game passes the size of its own SDK's struct. `SteamUGCQueryCompleted_t` had 24
bytes before the cursor was added and has 280 now, and 3402 holds the details
struct above.

- **Observed in both clients' code:** a smaller size gets the first bytes of
  the result. A larger one gets the result and zeros, up to 1024 bytes in all, and
  what is behind that is not written.
- **The bridge does the same** for a result it converts. It converts the whole
  struct and then cuts or grows it. Before, any size but the table's got the Linux
  layout (D788, D1041). A result whose layouts agree goes to the client as before,
  now without a log line about its size.
- **An older game's 3402** has its `m_bCachedData` where today's struct has the
  first of the eight new bytes. It gets that byte, as from the Windows client.
- A negative size is a fault before the client is asked, as the result could not be
  read again (D1041).

## Sources

- **Names and slots:** the flat exports of the shipped `steam_api64.dll` copies, and
  the vtables of both clients, which have as many slots in each version. Two
  pairs of overloads in 015 and later (`CreateQueryAllUGCRequest`,
  `GetQueryUGCKeyValueTag`) have the other order on Windows.
- **Signatures and callback members:** Valve's reference for ISteamUGC, which
  describes version 015.
- **Not on that page:** `SetAllowLegacyUpload`, `RemoveAllItemKeyValueTags`, the
  date ranges, the cursor form of the query, `GetQueryFirstUGCKeyValueTag`, the
  methods new in 020 and 021, `SetItemTags`' third argument, and the `bool` that 021
  adds to `GetNumSubscribedItems` and `GetSubscribedItems`. Their arguments come
  from what `lsteamclient` (Proton 11.0, read for behaviour only) loads and what the
  clients' code uses.
- **Callbacks:** members from the page, ids and both sizes from the clients' code.
  Neither names 3419, so it is left out. The numbers after the page's last member in
  3401, 3404 and 3405 are `undocumented`. In 3401 they hold the next page's
  cursor: a query by cursor fills them and one by page leaves them empty.

`SteamParamStringArray_t` is a pointer and an `int32`, the same on both sides, so it
is a plain pointer. `GetItemInstallInfo` gives its folder, and
`BInitWorkshopForGameServer` takes one, by D1043's rules. A URL of
`GetQueryUGCAdditionalPreview` is not rewritten.

## Checks

- **Host tests:** every slot of the five versions with junk in the upper bits;
  every refused method, called twice with bad pointers, never reaching the client;
  both details structs with guard bytes, on success and on failure; the install
  folder; each callback; results asked for in the older sizes, larger ones and past
  1024.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22): all 54
  versions give an object and four new lines pass. They read only, and print no
  title, author, ID or number.
  - `ugc.query`: a public query for Spacewar's items, by page and by cursor. Each
    item is read through all five versions, which agree, with nothing written behind
    either size of the struct. Page 0 is refused, which tells the two overloads
    apart.
  - `ugc.older-result`: 3402 asked for in the size of an SDK before 020 and in
    today's, with the same first bytes and nothing written behind either.
  - `ugc.subscribed`: the number of subscribed items is the same in every version.
  - `ugc.refused`: `StartItemUpdate` gives the invalid handle and `SubmitItemUpdate`
    no call.
- **No game run.** No log here shows a game that calls the interface.
- **Not exercised live:** subscribing, downloads and 3405, 3406, 3407 and 3418;
  playtime; the agreement's window; key-value tags and additional previews; the
  folder of an installed item, as asking for it marks the item as used.

**Amends.** D787's interface set and its rule that a refused method answers 0.
D788 and D1041 on a result size other than the table's. D1045 on a `bool` that
returned false.

**Rules out.** Forwarding a publishing, vote, favourite or dependency call for every
game. Answering 0 where the API's invalid handle is all ones. Guessing a details
struct from anything but the interface version.
