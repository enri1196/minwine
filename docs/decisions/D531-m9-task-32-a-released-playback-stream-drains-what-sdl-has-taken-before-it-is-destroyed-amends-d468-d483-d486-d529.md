# D531. M9 Task 32: a released playback stream drains what SDL has taken before it is destroyed (amends D468, D483, D486, D529)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D1600
- **Superseded by:** —

**Decision.** Closing a playback stream (CLOSE, which a WASAPI client's
last `Release` sends) no longer destroys its SDL stream and logical
device at once. The platform's stream table:
1. frees the slot at once, so the id is stale from that moment, as before;
2. clears SDL's queue (`SDL_ClearAudioStream`): frames the engine has not
   read are discarded, as Windows discards an endpoint buffer's unread
   frames at `Release`;
3. keeps the SDL stream and its logical device, paused or running as they
   were, for a drain time, then destroys them. The drain time is twice
   SDL's device buffer at the device's rate, at most 100 ms.

A capture stream, an invalidated stream, and a playback stream whose
callback has not run within the drain time close at once, as before. At
the process's end (`stop_platform`, before SDL's audio quits), the table
waits for the remaining drain deadlines, at most 100 ms in all, and then
destroys everything. The main session decided this on 2026-11-29 and
recorded it under Task 32: the need comes from WASAPI's Windows
semantics. Task 31 stays [DONE]; this is a follow-up, not a reopening.

**What was seen (D529 item 3's "to check", now closed).** Task 32
slice 16's first `m9_wasapi_physical` stopped and released each client as
soon as its padding reached 0, and its `audio-loopback` run lost the end
of tone B. In Task 32 slice 18, three versions of the fixture ran twice
each in the owned PipeWire instance (D470). The tone lengths were measured
from the recorded monitor (`capture.f32`), independently of xtask's
checks:

| version | exit | tone A (mix format) | tone B (44100 Hz, AUTOCONVERTPCM) |
|---|---|---|---|
| `Sleep(100)`, then `Stop` and `Release` (slice 16) | 0 | 28798 frames, full | 28798 frames, full |
| `Stop` and `Release` at padding 0 | 1 | 28670 frames, 128 short | 27645 frames, 1154 (24 ms) short |
| `Stop` at padding 0, `Sleep(100)`, then `Release` | 0 | full | full |

So `Stop` loses nothing: it pauses the logical device, and what SDL has
already handed to PipeWire still plays. `Release` loses the tail.

**Why.** CLOSE dropped `sys`'s `AudioStream`. That calls
`SDL_DestroyAudioStream` and `SDL_CloseAudioDevice`. In the pinned SDL
3.4.20, closing the last logical device on a physical device closes the
physical device (`SDL_CloseAudioDevice`, then `ClosePhysicalAudioDevice`),
and the PipeWire backend's `CloseDevice` destroys its `pw_stream` without
draining. SDL drains only for backends driven by its own audio thread
(`SDL_PlaybackAudioThreadShutdown` waits twice the device buffer, at most
100 ms). The PipeWire backend provides its own thread
(`ProvidesOwnCallbackThread`), so that wait never runs. SDL's PipeWire
stream is also not real-time (no `PW_STREAM_FLAG_RT_PROCESS`), so a
queued buffer is read by the graph one cycle later. The frames SDL took
last were still in its PipeWire buffer and the adapter when the stream
went. D468 and D473 count exactly those frames as read: padding is SDL's
queue, and the position is `written - padding`.

**Windows.** `GetCurrentPadding` gives the frames in the endpoint buffer
that the engine has not read. Frames it has read are already in the
engine's mix and the device's buffer. `Stop` and `Release` do not take
them back, and they play. This is an inference from the documented
meaning of padding and stream latency, not a native observation. A
program that plays a short sound, waits for the padding to drain (or for
its last event) and then releases the client, or that exits, therefore
hears the whole sound on Windows. Before this entry, under minwine it lost
up to about 24 ms and could end with a click, whenever its stream was the
last on the endpoint. waveOut and PlaySound (Task 33) run over the same
clients.

**The rule's bound.** The drain time reuses SDL's own rule for its
threaded backends: twice the device buffer (`DeviceFormat::sample_frames`
at `DeviceFormat::freq`), at most 100 ms. For 1024 frames at 48000 Hz that
is about 43 ms, which covers the 24 ms measured. A stream drains only
when its callback ran within that time: it was running, or it stopped
just before. A stream that stopped earlier has nothing left in SDL or
PipeWire. At most `MAX_STREAMS` (64) streams drain at once. A close
beyond that destroys at once.

**Threads and locks.** One host thread destroys each stream at its
deadline. It starts when the first stream starts draining and ends when
none is left.
- It does not hold the list's lock while it calls SDL. It takes the
  expired entries out of the list first, then drops them.
- A condition variable wakes it when a stream is added, so a stream that
  joins later with an earlier deadline is not destroyed late.
- It holds a second lock, `reaping`, while it drops the entries it took.
  `close_all` takes that lock after its own drops and before it returns,
  so SDL's audio never quits under a drop in progress. The order is
  `reaping` before the list, never the reverse.
- Destruction goes through `sys`'s `AudioStream` drop. That drop also
  holds `sys`'s gate across its SDL calls and does nothing once SDL's
  audio has quit.

The guest's `Release` never waits.

**What changes.**
- D468 "Close" (amended): a playback stream that ran within the drain time
  is cleared and destroyed after the drain time instead of at once.
  Everything else in D468 stands. Padding stays SDL's queue, and the
  position stays frames SDL took, not frames played.
- D483 and D486 (amended): the client's last reference (D486 item 2)
  still sends CLOSE, and the client's id is stale at once. What SDL has
  taken still plays, as on Windows.
- D529 item 3 (amended): its "to check" is settled as above.
  `m9_wasapi_physical` no longer waits 100 ms before `Stop`. It stops and
  releases at padding 0, so `audio-loopback` checks the tail on every run.
  `m9_waveout_physical` already closes right after its last `WHDR_DONE`.

**Tests.** The platform's mock tests check:
- a closed playback stream that ran within the drain time keeps its
  backend, with its queue cleared, until its deadline;
- capture, invalidated and long-idle streams close at once;
- the id is stale at once;
- at most 64 streams drain;
- `close_all` waits for the drain deadlines and then destroys everything;
- `close_all` does not return while a drop that the drain thread started
  is still in progress (a mock whose drop blocks on a barrier);
- the drain thread wakes for a stream added with an earlier deadline.

The audio-loopback profile's `m9_wasapi_physical` failed before the change
(tone B 1154 frames short) and passes after it.

**What it rules out.**
- Making padding count frames SDL holds downstream. That would change what
  WASAPI's padding means.
- A wait inside the guest's `Release`: Windows' `Release` does not block.
- An unbounded drain at exit.

**Still to check.** No native run has observed a released stream's tail on
Windows. Task 48's native/physical matrix owns that check, for example a
VB-CABLE render-to-capture run that releases at padding 0.
