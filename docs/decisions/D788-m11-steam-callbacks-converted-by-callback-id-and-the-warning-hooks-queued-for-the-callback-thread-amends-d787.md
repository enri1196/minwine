# D788. M11: Steam callbacks converted by callback id, and the warning hooks queued for the callback thread (amends D787)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D789, D915, D1040, D1041, D1043, D1044, D1045, D1049, D1052, D1180, D1211
- **Superseded by:** —

**Decision.** Slice 2 of the Steam client bridge (D787 "Slices", item 2)
forwards `Steam_BGetCallback`, `Steam_FreeLastCallback` and
`Steam_GetAPICallResult`:

- each callback and call-result struct is converted from the Linux layout
  (4-byte packing) to the Windows one (8-byte packing) by callback id;
- `SetWarningMessageHook` is forwarded through a queue that the guest
  thread asking for callbacks drains.

Four `MinwineSteam` operations are appended:

- `BGET_CALLBACK` (6);
- `FREE_LAST_CALLBACK` (7);
- `GET_API_CALL_RESULT` (8);
- `NEXT_CLIENT_CALL` (9).

The ABI is in `docs/abi.md` ("M11 steamclient64.dll's call"). `cargo xtask
steam-check` now gets one read-only request's callback and its call result
through `SteamAPI_RunCallbacks`.

## What changes in D787

- **The warning hook.** D787 refused `ISteamClient::SetWarningMessageHook`
  until this slice. It now has a conversion of its own, `warning-hook`,
  used by SteamClient023 slot 21 and SteamUtils010 slot 16.
- **The description** (`api/steam/interfaces.txt`) gains three things:
  - `callback <id> <Name> <member>:<kind>[*<count>] ...` lines;
  - the `warning-hook` conversion;
  - the `path` argument kind.

  `cargo xtask steam-gen` writes `nt_types::steam::CALLBACKS`. For each
  struct it computes both layouts: every member at its natural alignment,
  capped at 8 for Windows and at 4 for Linux.
- **Newly forwarded methods** on SteamUtils010:
  - `IsAPICallCompleted` (slot 11);
  - `GetAPICallFailureReason` (slot 12);
  - `CheckFileSignature` (slot 19, with a `path` argument).
- **The three callback exports** change from "not bridged" to bridge
  exports written by hand.

## What a game's steam_api64.dll does with callbacks (observed)

From the disassembly of Deadlock's `steam_api64.dll`. The addresses are
in `docs/m11-evidence/steam-layer/README.md`.

- **Asking for a callback.** `SteamAPI_RunCallbacks` calls
  `Steam_BGetCallback(pipe, &msg, &local)`, with three arguments.
- **The message it reads.** `m_hSteamUser` is at 0, `m_iCallback` at 4,
  the payload pointer at 8 and its size at 16, so the Windows
  `CallbackMsg_t` is 24 bytes. lsteamclient gives the Linux one as 20
  bytes.
- **Dispatch.** Each object registered for the id gets its vtable slot 1
  with the payload. The dispatcher then zeroes the payload, so the
  payload must be writable. Then it calls `Steam_FreeLastCallback(pipe)`.
- **Call results.** steam_api64.dll registers its own handler for
  callback 703. For the call handle at offset 0 of that callback, the
  handler:
  1. calls `Steam_GetAPICallResult(pipe, call, buffer, size, id, &failed)`,
     taking the size and the id from the registered call-result object;
  2. calls the object's vtable slot 0 with `(buffer, failed, call)`.

  This copy does not use the 703's `m_cubParam`.
- **Struct contents.** The members of `SteamAPICallCompleted_t`
  (`SteamAPICall_t m_hAsyncCall`, `int m_iCallback`,
  `uint32 m_cubParam`) and `CheckFileSignature_t`
  (`ECheckFileSignature m_eCheckFileSignature`, values 0 to 4) are from
  Valve's public `ISteamUtils` reference. The reference gives no callback
  ids. 703 is the id the dispatcher registers. 705 is the `m_iCallback`
  the client sent for the `CheckFileSignature` call in steam-check's run.
- **SteamUtils010 slot 14.** `SteamAPI_RunCallbacks` first calls
  SteamUtils010 slot 9 (`GetAppID`), then slot 14 with no argument. Slot
  14 has no flat export and no public name, so it stays anonymous: logged
  once, returns 0. The callbacks arrive without it.

## Behaviour read from lsteamclient

The files are those D787 lists (`steamclient_main.c`, `unixlib.cpp`,
`unix_private.h`), read for behaviour only, under the user's point 2.

- **Which structs are converted.** Callbacks and call results are
  converted by callback id, and so is the `m_cubParam` of
  `SteamAPICallCompleted_t`. That member names the size of the result the
  game will ask for, which is the Windows size.
- **Where queued calls run.** Queued client-to-guest calls are run inside
  `Steam_BGetCallback`, on the thread asking for callbacks.

minwine takes these two points. The struct table, the converter, the
queue and its record are minwine's own: they come from the public members
and the observed dispatcher above.

## The rules

1. **Layouts.**
   - **Sources.** The members and their types come from Valve's public
     API reference. Each id comes from what a shipped binary or a run
     shows, and is cited on its line.
   - **Callbacks described now.** Only 703 and 705. 703's `m_cubParam` is
     rewritten to the Windows size of the callback its `m_iCallback`
     names, when the table describes that callback.
   - **An id the table lacks** is passed as the client laid it out,
     logged once per id. In most structs the two layouts agree. They
     differ only where an 8-byte member would start at an offset that is
     not a multiple of 8, or where a struct holding an 8-byte member would
     end at one. A game that meets such a struct gets a line, and slice 3
     adds God of War's structs.
   - **Internal ids.** The client also sends its own internal ids
     (1040044, 1100035, 1100038 and 1270006 in steam-check's run). It
     sends them because the slot-30 check answers "registered" (D787).
     steam_api64.dll drops any id that nothing registered for.
   - **A size the table does not expect** is passed as it came, logged
     once.
2. **The payload** is a host buffer: 8-byte aligned, writable, and in the
   Windows layout. It stays until `Steam_FreeLastCallback` of the pipe or
   the pipe's next callback, the same lifetime the client gives its own.
   The guest reads and writes it in place (D89). If the message cannot be
   written to the guest, the callback is released on the host, so the
   pipe moves on.
3. **Call results.** When the layouts agree, the client writes the
   guest's buffer directly. Otherwise the client writes a host buffer of
   the Linux size, and the host writes the converted bytes to the guest's
   buffer. A size other than the table's Windows size is passed as it is,
   logged once.
4. **Warning hooks.**
   - **The function the client gets.** The client gets a host function in
     place of the guest's: one per describing slot, out of four. NULL
     stays NULL.
   - **Queueing.** Each message is copied, up to 4096 bytes, into a host
     queue of at most 256 messages. Later ones are dropped and counted in
     a log line.
   - **Running.** `Steam_BGetCallback` runs the queued calls, oldest
     first, on its own thread before it asks for a callback, at most 64
     per call. The text is cut to 1023 bytes. A message whose hook was
     cleared after it was queued is skipped.
   - **Difference from Windows** (inferred, not observed: which thread
     Valve's Windows client calls the hook on). On minwine a message
     waits until the game next asks for callbacks, and it runs on that
     thread.
   - **Later kinds.** The record carries a kind, so the other
     client-to-guest calls lsteamclient lists (networking debug output,
     the matchmaking response objects) can be added when a target needs
     them.
5. **File names (`path`).**
   - **What is forwarded.** Only a bare name with no `\`, `/` or `:`.
     Windows paths are not converted yet. A method given a path is logged
     once and returns 0 without a call; for `CheckFileSignature`, 0 is
     `k_uAPICallInvalid`.
   - **A known difference.** The client resolves a bare name against the
     host process's working directory, not the guest's current directory.
   - **Later.** Converting paths waits for a target that passes one.
6. **Not bridged yet.**
   - SteamUtils010 slot 13. It is inferred from the public reference's
     order to be `GetAPICallResult`, but the flat exports did not resolve
     it.
   - SteamUtils010 slot 14.
   - The legacy `Steam_*` exports other than the three above.

## The check

`cargo xtask steam-check`'s program now does four more things after the
slice 1 lines:

1. It sets a warning hook (`warning-hook: set`).
2. It calls `ISteamUtils::CheckFileSignature` with
   `minwine-steam-check-no-such-file.bin`, a bare name that exists nowhere
   (`check-file-signature-call: yes`).
3. It registers a callback for 703 and a call result for 705, then calls
   `SteamAPI_RunCallbacks` every 50 ms for up to 10 seconds. It wants:
   - a 703 for its call naming 705 with size 4
     (`call-completed-callback: yes`);
   - a `CheckFileSignature_t` that has not failed, with a documented value
     (`check-file-signature-result: yes`).
4. It clears the hook and unregisters both objects before
   `SteamAPI_Shutdown`.

The request is read-only. Nothing touches stats, achievements, cloud,
friends or purchases. The program prints relations only, and never the
hook's text. Its callback objects have the shape the observed dispatcher
uses: a vtable with the call-result `Run` at slot 0, the callback `Run`
at slot 1 and the size at slot 2; a flags byte at 8; the id at 12.
