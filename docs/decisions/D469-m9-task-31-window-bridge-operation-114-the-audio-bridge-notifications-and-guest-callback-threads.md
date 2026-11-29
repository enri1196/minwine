# D469. M9 Task 31: window-bridge operation 114, the audio bridge, notifications and guest callback threads

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D475, D478, D550
- **Superseded by:** —

**Decision.** Guest audio DLLs reach the service (D467, D468) through a
new window-bridge operation, `AUDIO` (114), the ledger's private
`audio-service-bridge`. Like `GAMEPAD` (112) and `DINPUT` (113), it gives
the calling thread no message queue. Its selectors copy guest data once,
on the calling thread. Progress and device changes reach the guest by
signalling NT event objects that the guest supplied. Guest callbacks
(WASAPI event handlers, waveOut callbacks, XAudio2 voice callbacks) run on
ordinary guest threads that the API DLLs create and that wait on those
events. The host never calls a guest address to deliver audio progress,
and no SDL callback ever leads to guest code. This follows D466 to D468,
D220 and D232.

**Why guest-created threads.** This is how Windows does it. AudioSes and
winmm create their own threads inside the program's process: an
event-driven WASAPI client waits on its own event, winmm runs
`CALLBACK_FUNCTION` callbacks on a thread of its own, and XAudio2 calls
voice callbacks on its engine thread. A guest thread made with
`CreateThread` already has its TEB, loader, TLS, SEH and exit behaviour,
so it needs no new Task 03 registration. The task's instruction 4 asks for
Task 03 contexts only "where guest callbacks must execute on a dedicated
audio thread". No audio API in Tasks 32 to 34 needs the host to start that
thread. The guest needs no stack switch and no callback admission, and no
callback can outlive a module, because a guest DLL's thread is that DLL's
own business.

FAudio (Task 34) calls its own C callbacks on its native engine thread.
Task 34 relays those through this same service queue to a guest thread;
it never calls the guest pointer from FAudio's thread.

**Selectors** (the argument layouts go into `docs/abi.md` with the
implementation; each answer is an NTSTATUS plus copied-out data):
- `START`: start the audio part, or report `restriction audio-unavailable`
  (D467). Idempotent.
- `ENDPOINTS`: copy out the endpoint table: GUID, direction, state,
  default flag, name as UTF-16, and SDL's device format. Returns the table
  generation.
- `NOTIFICATIONS`: drain the process's endpoint notifications (D467),
  with the `lost` flag.
- `NOTIFY`: set or clear the NT event signalled when a notification is
  queued.
- `FORMAT`: check a format against D468's accepted set and an endpoint,
  for IsFormatSupported-style questions. Answers supported or refused, with
  the reason; it never invents a "closest" format.
- `OPEN`: open a stream. Takes the direction, the endpoint (GUID or
  default), the format, the capacity and an optional event handle. Answers
  the stream id.
- `CLOSE`.
- `START_STREAM`, `STOP_STREAM`, `RESET`.
- `WRITE`: a guest pointer, a frame count and a silent flag; accepted
  whole or refused whole (D468).
- `READ`: a guest pointer and maximum frames; returns frames and flags
  (discontinuity).
- `STATUS`: state, epoch, padding, the counters, `device_buffer_frames`,
  the callback time and the query time.
- `GAIN`: SDL's scalar stream gain, plus optional per-channel factors
  applied by the copy (D468).

Every selector checks its arguments before touching anything:
- the stream id's slot and generation, and that the stream belongs to this
  process;
- that the direction fits the selector;
- frame counts against the capacity, with checked multiplication by the
  frame size;
- that guest ranges are readable or writable through the guarded copy
  (D92).

A failed guarded copy answers `STATUS_ACCESS_VIOLATION`, and a write that
fails that way changes no state. A bad event handle answers as
`NtSetEvent` would. The operation keeps the event *object*, as DirectInput
does (D463, `NtLayer::event_object`), so a closed handle does not drop a
stream's notifications.

**The relay.** Each stream has one non-blocking, close-on-exec eventfd
that its SDL callback writes (D468). The runtime watches it with the
reactor's background watch (Task 10, D257, D298). On each wake, on the
reactor thread and without any SDL lock, the watch:
- signals the stream's NT event, if one was given;
- for capture, trims the queue past the capacity and counts the
  discontinuity (D468);
- re-arms.

Endpoint notifications are queued on the main thread after a pump, which
then signals the `NOTIFY` event. The main thread never waits for a guest
or for the windows lock across a round trip (D231, D454's waker rule).

**Bounds.**
- A process holds at most 64 streams, so at most 64 eventfds and 64
  reactor watches.
- One `WRITE` or `READ` moves at most the stream's capacity.
- The staging buffers are allocated once, at open.
- The notification queue holds 64 entries (D467).
- A stopped process closes every stream in `stop_platform`, before SDL's
  audio subsystem quits.

**Rules out.**
- A new exported Windows API.
- Host-initiated guest calls for audio progress.
- A guest pointer passed to SDL or FAudio as a callback.
- Data copied through the main thread.
- A notification that depends on the guest keeping its event handle open.
