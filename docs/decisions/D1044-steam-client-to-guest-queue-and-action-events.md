# D1044. M11: one queue for every call the Steam client makes on the game, Steam Input's action events, and RunFrame runs them (amends D787, D788, D817, D915, D1039)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1052, D1054
- **Superseded by:** —

`EnableActionEventCallbacks` of SteamInput005, 006 and 007 is bridged. The
client gets a host function that queues each event, and the game's function
runs from `RunFrame`, on the thread that called it. The queues of D788 and D915
become one queue for every kind of call the client makes on the game, and a
`pump` flag in the description names the methods after which the guest thunk
runs it. This is slice S6 of `docs/steam-bridge-plan.md` (its conversion C7,
the Steam Input part). No method is tagged `needs-c7` any more.

## What Windows does

From Valve's reference (`ISteamInput`, read on 2026-12-22):

- The interface "supports one callback at a time".
- The callback is called from within `RunFrame` or `SteamAPI_RunCallbacks`. The
  page suggests running `RunFrame` on a thread of the game's own for lower
  latency; the calls then come on that thread.
- `SteamInputActionEvent_t` holds the controller handle, the event type, and a
  union of an analog and a digital arm: the action handle and its data.

Observed in Proton 11.0's `lsteamclient.so` (behaviour only): the three
versions keep the game's function in one variable, and an event is copied as 33
bytes, unconverted, for 64-bit and 32-bit programs alike.

Inferred from the two: the struct is packed to one byte on both sides, for the
members the reference lists take 33 bytes only that way. The plan expected
different layouts and a conversion; the event is copied as it is. The offsets
are in `docs/abi.md`. No event has been seen live (see "Checks").

## The callback

- **One guest function per process**, whichever object or version registers it.
  A second call replaces it, also from another version; NULL from any clears
  it.
- **The function is looked up when the event is delivered.** Events that wait
  go to the replacement, and are skipped once it is cleared.
- **An event raised inside a bridge call is for the thread that made the
  call.** Otherwise the main thread's `SteamAPI_RunCallbacks` could take the
  events of a game's input thread. An event the client raises on a thread of
  its own goes to the first thread that asks.

## The queue

- **One queue, one order.** The kinds are the warning hook, the server
  browser's response calls and the action events. They run in the order the
  client made them. Until now every waiting warning came before every response.
- **One record:** the kind, an argument, the guest function or object, then the
  bytes. A record carries at most 1023 bytes. A longer text is cut; a longer
  struct is not delivered. The networking callback structs the plan adds later
  are about 700 bytes and fit.
- **Each kind has its own bound**, so a flood of one takes no room from the
  others: 4096 warnings (256 until now) and 4096 events. Response calls keep
  D915's 16384, for a server list answers thousands of servers. What is dropped
  is counted and logged by kind.
- **A new kind** needs a number in `steam_abi::client_call`, a host function
  that queues its bytes, and an arm in the guest's `run_client_calls`. The kinds
  of the networking slices are not added here.

## The pump

- **`pump`** on a method line: the guest thunk runs the queued calls after the
  forwarded method, on the calling thread. `ISteamUtils::RunFrame` has it in
  its four versions. `steam_api64.dll` calls that method from
  `SteamAPI_RunCallbacks`, the thread that asks for callbacks.
- **`pump=action-event`** runs only the action events, and is on
  `ISteamInput::RunFrame`. A game may call that on its input thread, where a
  warning or a server-browser answer must not run.
- `ISteamController::RunFrame` has no flag: that interface has no such callback.
- **The promises of D788 and D915 hold.** Warning hooks and response methods
  still run only on a thread that is running Steam's callbacks, never on a
  client thread and never with a bridge lock held. They can now run a little
  earlier, in the `RunFrame` of the same `SteamAPI_RunCallbacks`.

## A callback that pumps again

A game's function may call `RunFrame` or `SteamAPI_RunCallbacks` itself.

- No lock is held while it runs.
- The inner pump takes the oldest waiting calls, so the order is kept.
- At most four pumps nest on a thread. A fifth runs nothing, and what waits
  stays for the ones around it.
- A pump ends after 256 calls, those of the pumps inside it included. The rest
  waits for the next. This keeps D788's bound, now with nesting.
- The host knows a pump by the address of its buffer on the guest's stack. One
  that an exception left is forgotten when the thread pumps again from the same
  depth or above. A program that leaves four pumps by exceptions, each deeper
  than all its later ones, or that abandons fibers inside them, would get no
  more calls on that thread; none is known to.

## Checks

- **Host tests:** both arms of the event byte for byte, the owning thread, the
  order across kinds, each bound, a cleared and a replaced function, the kinds
  a pump asks for, nesting, the 256 limit, and pumps left by an exception. The
  generator refuses `action-event` in any other shape and `pump` on a method
  that is not a forwarded `void` one without paths.
- **Live** (`cargo xtask steam-check --bridge`, app 480, 2026-12-22): the
  client takes the callback set through SteamInput007, replaced through 005
  and cleared, with `RunFrame` after each. No event arrived: a controller's
  receiver was plugged in, but nobody pressed anything, and the program selects
  no action set. So delivery of a real event is untested. A LAN server
  list completes on the requesting thread with `ISteamUtils::RunFrame` alone,
  no callback asked for.

## Left

- `ISteamInput::GetAnalogActionData` is described as returning 16 bytes
  (`sret-16`, D817). The struct is 13: a v165 `steam_api64.dll` copies 8, 4 and
  1 bytes, and `lsteamclient` writes 13. The bridge writes three bytes past it.
  This slice does not change it.
