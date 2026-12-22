# D1041. M11: ISteamUtils::GetAPICallResult shares one converted path with Steam_GetAPICallResult (amends D787, D788, D1040)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1049
- **Superseded by:** —

`ISteamUtils::GetAPICallResult` is bridged in SteamUtils007, 009, 010 (slot
13) and 011 (slot 12). It has its own conversion in the description,
`api-call-result`. It and the export `Steam_GetAPICallResult` run the same
code: same layouts, same rules, same errors, one log line per id for both.
This is slice S3 of `docs/steam-bridge-plan.md` (its conversion C5).

**Why.** A game can read its call results itself through this method, instead
of using Valve's dispatcher. Clair Obscur calls it: the "not bridged yet" line
is in its logs. Until now a game got false every time. A plain forward would be wrong: the client would write the
Linux layout into a buffer the game reads as the Windows one.

## The rules

- **D788's rules for call results hold at both entry points.** The expected id
  picks the layout. When both sides agree, the client writes the game's buffer
  itself. Otherwise it writes a host buffer of the Linux size, and the host
  writes the Windows bytes. An id without a layout, or a size other than the
  Windows one, passes as the client lays it out, logged once.
- **The client sees the call the game made.** The method is called through its
  own slot of the client's object, not through the export.
- **The pointer to the failed flag** goes to the client as it is, NULL too.
- **A converted result the game's buffer cannot take** is a fault: the method
  returns false and logs it once. The result is then lost (below).
- **The shape is fixed.** The generator accepts `api-call-result` only as
  `bool int ptr int int ptr`.

## Sources

- **The signature:** Valve's public ISteamUtils page. It describes the method
  as the backend of the CallResult wrapper. D1040's note in
  `api/steam/interfaces.txt` had it among the methods the page lacks; that is
  corrected.
- **The slots:** the flat wrappers of shipped `steam_api64.dll` files (D1038's
  tables). For 007, which none of them has, lsteamclient.
- **Read from Proton 11.0's lsteamclient** for behaviour: it calls the
  object's own slot (13, and 12 in 011) with the arguments in the public
  order, and converts by the expected id with the function it uses for the
  export.

## What the client does (observed 2026-12-22, as Spacewar)

- **It gives a result once.** The first read of a completed call is true with
  the result. Every later read, at either entry point and in either order, is
  false with the failed flag set and the buffer untouched.
  `GetAPICallFailureReason` is then 2, by Valve's list a handle that no longer
  exists.
- **A read that faults has used the result up.** The next read is false.
- **NULL for the failed flag** is accepted.
- **A read with the wrong expected id also uses it up:** it was true with the
  failed flag set, and the right id then got only zeros.

## The probe

`steam-check --bridge` has one more line, `utils.get-api-call-result:
same-as-export`.

- Because a result is given once, each of the five ways (the export and four
  SteamUtils versions) reads a call of its own.
- The plan suggested `FileDetailsResult_t` (1023). For Spacewar every bare
  file name tried gave "not found" with every other member zero, which shows little of
  the layout. The probe asks for the details of a workshop item that does not
  exist: `RemoteStorageGetPublishedFileDetailsResult_t` (1318, 9760 bytes on
  Windows, 9748 on Linux) repeats the ID it was asked, at 8 on Windows and at
  4 on Linux.
- Only the first 16 bytes are compared. The rest holds whatever was in the
  client's memory, and differs from call to call.

## Runs

- **`steam-check --bridge`, 2026-12-22:** passes, all 46 versions and all
  eighteen checks. `steam-check` passes as before; Valve's dispatcher reads its
  result through the export.
- **No game run exercised the method.** Clair Obscur is the game known to call
  it, and its launch needs the user's yes.

**Amends.** D787's interface set and conversions. D788's point 6, which left
SteamUtils010's slot 13 unbridged; it is `GetAPICallResult`, as D788 inferred.
D1040's list of what waits. The tag `needs-c5` stays defined, and no line uses
it.

**Rules out.**
- Forwarding the method without the conversion, or answering it through the
  export.
- Keeping a copy of a result so that a second read succeeds: the client gives
  it once.
