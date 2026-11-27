# D478. M9 Task 32: operation 114 selector EVENT sets a stream's event after OPEN (amends D469, D475)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Window-bridge operation 114 (`AUDIO`, D469) gains
selector 14 `EVENT`, `[id, event handle]`, the next free
selector after `GAIN` (13). It sets the NT event that
stream `id`'s relay signals (D475 item 7), or clears it with a handle
of 0. It replaces any event given at OPEN or by an earlier `EVENT`.
Everything else about OPEN and the relay stands as D469 and D475 say.

**Why.** WASAPI gives the event after the stream exists:
- A client calls `IAudioClient::Initialize` with
  `AUDCLNT_STREAMFLAGS_EVENTCALLBACK`, then `SetEventHandle`, then
  `Start`.
- Microsoft documents `SetEventHandle` as failing with
  `AUDCLNT_E_NOT_INITIALIZED` before `Initialize`.
- `Start` fails with `AUDCLNT_E_EVENTHANDLE_NOT_SET` when a client
  initialized for event callbacks never set one.

Task 32's `Initialize` opens the stream (OPEN), because it must answer
`GetBufferSize` with the capacity OPEN grants (D474 item 1). The event is
not known at that point.

The alternatives are worse:
- *Reopening the stream at `SetEventHandle`* loses anything written in
  between and can change the capacity already reported.
- *A DLL thread that waits on its own event and sets the client's event*
  adds a thread and a scheduling delay to every buffer period.

This does not depend on the native probe (D477 item 2). Whether a second
`SetEventHandle` replaces the first is the DLL's question, answered by
the probe's `render-seteventhandle-again` line. The bridge supports
replacing either way.

**The selector.** Its answer follows D475 item 1. The unknown-selector
checks (the runtime's tests and the `m9_audio_service` fixture send 77
and 99) stay valid.
- *Arguments.* An `id` that is 0, stale, or another process's stream
  answers `STATUS_INVALID_HANDLE`, before the handle is looked at. A
  non-zero handle is checked as `NtSetEvent` would check it
  (`STATUS_INVALID_HANDLE`, `STATUS_OBJECT_TYPE_MISMATCH`,
  `STATUS_ACCESS_DENIED`). A refused handle changes nothing.
- *What it keeps.* The operation keeps the event *object*, as OPEN does,
  so closing the handle afterwards does not stop the signals (D469).
- *States.* It is allowed in every stream state, invalidated included, so
  that a client can still be woken to see `AUDCLNT_E_DEVICE_INVALIDATED`.
  Like every stream selector, it never starts the audio part (D475
  item 3).
- *Timing.* The new event receives every signal decided after the answer.
  A wake that was being handled when `EVENT` ran may still signal the
  previous event, once.
- *Locks.* It takes only the runtime's stream-metadata lock, never a
  stream's lock or an SDL call (D474 item 6).

`docs/abi.md`'s "M9 audio service" table gains the row, and
`nt_types::window::audio` gains the constant. The runtime's tests cover
setting, replacing and clearing an event, the stale id, the bad handles
and the closed handle.

**Rules out.**
- Reopening a stream to attach its event.
- A guest relay thread between the stream's event and the client's.
- Renumbering or reusing any of operation 114's selectors.
