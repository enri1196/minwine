# D1048. M11: ISteamHTTP 002 and 003, and its three callbacks (amends D787, D1001)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The Steam bridge describes `STEAMHTTP_INTERFACE_VERSION002` and `003` and
forwards all 25 methods of each to the user's Linux client. 002 was known by its
slot count alone (D1001): a game got an object whose methods did nothing. 003 is
new: it got NULL. Callbacks 2101, 2102 and 2103 reach the game in the Windows
layout. This is slice S10 of `docs/steam-bridge-plan.md`.

None is refused, none is unbridged, and none is `social` (D1046): a request goes
to a server the game names, not to another player.

## Sources

- **Names and slots:** the flat exports of the shipped `steam_api64.dll` copies
  (NieR's for 002, the others for 003). All tables agree with each other and with
  `lsteamclient`. No method is overloaded.
- **Signatures and callback members:** Valve's reference for ISteamHTTP.
- **Widths:** what `lsteamclient` (Proton 11.0, read for behaviour only) loads for
  each argument. It is the same in 002 and 003 and agrees with the reference. The
  flat exports only jump to the slot.

Handles, timeouts, offsets and sizes are 32 bits, the context value 64. The two
`bool` arguments have their own kind (D915). Every pointer is to bytes or to one
number that is the same on both sides, so none needs a conversion:
`GetHTTPDownloadProgressPct` takes a pointer to one float, not a float.

## What the clients do (observed in their code)

- **002 and 003 differ in one method for a game.** 002's `CreateHTTPRequest` also
  turns off the check of the server's certificate for the new request, in the
  Windows and the Linux client. The rest is the same calls on the same inner
  object.
- **One difference between the platforms.** `SetHTTPRequestRequiresVerifiedCertificate`
  of 002 is a constant true in the Linux client; the Windows one forwards it. 003
  forwards it in both. The reference says that the check works on Windows and
  macOS only. The bridge gives the client's answer.
- **The client keeps no pointer of the game's.** Each method copies its texts, and
  `SetHTTPRequestRawPostBody` the whole body, into a message to the Steam process,
  sends it and waits for the answer. The Windows client does the same, so a game
  may free the body as soon as the call returns. Results are written before the
  call returns, NULL is left alone, and a buffer that the answer has too few bytes
  for is filled with zeros, on both sides.

## Callbacks

Members from the reference; ids and both sizes from where each client posts the
callback or answers the call with it.

| id | struct | Windows | Linux |
|---:|---|---:|---:|
| 2101 | HTTPRequestCompleted_t | 32 | 24 |
| 2102 | HTTPRequestHeadersReceived_t | 16 | 12 |
| 2103 | HTTPRequestDataReceived_t | 24 | 20 |

The context value follows a 32-bit handle: it is at 8 on Windows and at 4 on
Linux. 2101 answers the call of `SendHTTPRequest`. 2102 and 2103 are callbacks of
a streaming request.

## Checks

- **Host tests:** every slot of both versions with junk in the upper bits, NULL
  arguments, the slot past the end, all offsets, the three layouts, 703 announcing
  2101 with 32 bytes, a bad pointer, a size that is not Windows'.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22): one run, all
  50 versions give an object, and the new line `http.completed` passes. It sends
  one GET to a public Valve address that takes no key (the user's yes: Q21).
  - The call's result has the Windows layout: the request, the context value, status
    200, and a body size that `GetHTTPResponseBodySize` confirms.
  - Progress, the timed-out flag, a header and the body are read, with the bytes
    behind each buffer intact, through 003 and again through 002: the two versions
    share their requests.
  - A POST body is set on a request that is never sent, and a cookie container is
    made and released.
- **The line says when Steam got no answer** (`network-not-reachable`) and when no
  result came (`timeout`). Neither was seen.
- **No game run.** No game here is known to use the interface.
- **Not exercised live:** a streaming request with 2102 and 2103, cookies and
  parameters on a sent request, a sent POST, priorities, and
  `SetHTTPRequestRequiresVerifiedCertificate`.

**Amends.** D787's interface set, and D1001's list of the versions known by their
slot count.

**Rules out.** Sending a game's requests through minwine's own HTTP stack. Keeping
or copying a body for the client. Answering for the Linux client where its 002
differs from Windows'.
