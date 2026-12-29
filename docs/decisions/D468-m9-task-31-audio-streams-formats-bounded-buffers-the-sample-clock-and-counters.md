# D468. M9 Task 31: audio streams, formats, bounded buffers, the sample clock and counters

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D473, D474, D531, D1600
- **Superseded by:** —

**Decision.** A guest audio stream is one SDL logical device with one
bound SDL audio stream. Its input or output format is fixed when it opens.
Its capacity in frames is set by the opener and bounded. Its clock counts
frames that SDL took from it (playback) or delivered to it (capture), and
never claims frames a speaker played or a device latency. Underflow,
overflow, discontinuity and device loss each have a counter and a
notification. This follows D466 and D467. The rules are Windows' audio
model (an endpoint buffer that the audio engine reads, padding, position,
packet flags) in the units that SDL can measure.

**Opening a stream.** The opener gives the following:
- *A direction and an endpoint.* Either a stable GUID (a *fixed* stream) or
  "the default" (a *following* stream: SDL's
  `SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK`/`_RECORDING`, which SDL migrates when
  the default changes). Which Windows API uses which kind is decided by
  Tasks 32 to 34 from Windows' documented behaviour.
- *A format*, normalised from WAVEFORMATEX/EXTENSIBLE by the guest DLL.
  Accepted:
  - integer PCM: 8-bit unsigned, 16-bit, 24-bit packed, and 32-bit with 24
    or 32 valid bits (left-justified, as Microsoft defines
    `wValidBitsPerSample`);
  - 32-bit float;
  - 1 to 8 channels;
  - 1000 to 384000 Hz.

  24-bit packed samples are widened to 32-bit by the copy in safe code
  (below). Everything else goes to SDL unchanged, and SDL converts the rate
  and channels to its device format. A channel mask is mapped speaker by
  speaker to SDL's layout for that channel count, with
  `SDL_SetAudioStreamInputChannelMap` (or the output map for capture). A
  mask naming a speaker that SDL's layout lacks is refused, so no channel
  is silently dropped.
- *A capacity* in frames: at least one SDL device buffer and at most two
  seconds at the stream's rate. Task 32 may narrow these limits from native
  observation.
- *An optional notification event* (D469).

A process may hold 64 open streams. A stream's identity is a slot plus a
generation, so a closed stream's identity never names a new stream.

**States.** A stream is in one of these states:
- `Stopped`: after opening, after Stop or Reset. Its SDL logical device is
  paused with `SDL_PauseAudioStreamDevice`, and it keeps its queued data.
- `Running`: after Start (`SDL_ResumeAudioStreamDevice`).
- `Invalidated`: its fixed endpoint was removed (D467). It accepts only
  status, close and reset-free queries; data calls fail.

Each stream has its own logical device, so stopping one never pauses
another. SDL mixes the logical devices of one endpoint.

**Playback buffer and backpressure.**
- *A write* copies the guest's frames once, with the guarded copy of D92,
  into a per-stream staging buffer that is allocated at open and sized to
  the capacity. The write then widens 24-bit samples and applies optional
  per-channel factors (for Task 32's channel volumes; SDL has a scalar gain
  only). Last, it calls `SDL_PutAudioStreamData`.
- *A silent write* (Windows' `AUDCLNT_BUFFERFLAGS_SILENT`) reads no guest
  memory and puts silence.
- *Padding* is the frames still queued in the SDL stream
  (`SDL_GetAudioStreamQueued`, in the input format). It is exactly
  Windows' "written, not yet read by the engine".
- *Backpressure.* A write of more frames than `capacity - padding` is
  refused whole, with a distinct "would overflow" answer and an `overflows`
  count. Nothing is truncated, and the guest's API decides what to return
  (Task 32 returns `AUDCLNT_E_BUFFER_TOO_LARGE`).

The memory a stream holds is its staging buffer plus SDL's queue, and that
queue never exceeds the capacity.

**Capture buffer.** A read copies up to the requested frames from
`SDL_GetAudioStreamData` to the guest, through the staging buffer and the
guarded copy. The stream's put-callback marks data arrival (below). The
relay (D469), never the callback, then checks the stream: when more than
the capacity is waiting, it discards the oldest excess. It also counts a
*discontinuity*, which the next read reports as a flag (Windows'
`AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`). A capture stream therefore holds
at most its capacity plus one relay interval of data.

**The callback.** Each stream's SDL get-callback (playback) or
put-callback (capture) runs on SDL's device thread with the stream lock
held. It does only the following:
- reads the stream's queued amount (SDL's mutex is recursive, and the lock
  is already held);
- for playback, counts an *underflow* when the device asked for more than
  was queued while the stream was `Running` and had been written to, and
  adds the shortfall to `silent_frames`;
- stores the monotonic time of the call (vDSO `clock_gettime`) in an
  atomic;
- writes 8 bytes to the stream's eventfd (non-blocking; a full counter is
  a no-op).

It allocates nothing and reaches no guest memory, NT state, log or Rust
lock.
- *Shared state.* The callback's user data is a pointer to an `Arc`'d
  block of atomics. The block is freed only after the callback is detached
  with `SDL_SetAudioStreamGetCallback(NULL)`/`...Put...` (which takes the
  stream lock, so a running callback finishes first, as SDL documents) and
  the stream is destroyed.
- *Precision of the counts.* SDL documents its request size as possibly
  overestimating "a little". The number of underflows is therefore exact,
  but `silent_frames` is an upper bound, and the status says so.

**The clock.** Per stream, in the stream's own frames:
- `written` (playback) or `delivered` (capture): frames accepted from, or
  handed to, the guest since the last Reset;
- `consumed` (playback), which equals `written - padding`: frames SDL's
  device thread took. This is the **position** the service reports. It is
  monotonic between Resets, it stops while the stream is stopped, and it
  is measured, not interpolated;
- `captured` (capture): frames SDL put into the stream, including any
  discarded as overflow;
- `device_buffer_frames`: SDL's device buffer
  (`SDL_GetAudioDeviceFormat`), reported as SDL's buffer only;
- `last_callback_time`: the monotonic time of the latest callback, and the
  time of each status query, in the runtime's QPC units (D53).

Frames that SDL took have not yet been played. Between `consumed` and the
speaker are SDL's device buffer and PipeWire's graph latency, and neither
SDL nor this service measures them. The service therefore exposes no
latency figure, and no played-position figure. If a Windows API must
return a latency, its task decides what to return and documents that the
value is not a measurement. Loopback measurements of the real delay go
into evidence, not into an API answer.

**Lifecycle.**
- *Stop* keeps queued data and freezes `consumed`.
- *Start* resumes.
- *Reset* is valid only when stopped. It clears the SDL stream
  (`SDL_ClearAudioStream`), sets `written`, `consumed` and `captured` to 0
  and starts a new *epoch*, so every status carries its epoch and no stale
  position mixes into a new one.
- *Close* detaches the callback, destroys the SDL stream and logical
  device, and frees the slot.
- *Default migration.* A following stream keeps its format, counters and
  epoch across a migration. SDL converts to the new device's format, and a
  "rerouted" notification is queued (D467).
- *Suspend and resume.* No special handling: `consumed` does not advance
  while the system sleeps, and an underflow after resume is counted like
  any other. The service makes no claim about what Windows' clocks do
  across sleep.

**Testing.** Deterministic tests of the model use a mock backend with an
explicit "device takes N frames" step and no timing: padding, backpressure,
underflow counts, epochs, invalidation and capture trimming. The real SDL
path is tested against the owned PipeWire instance (D470).

**Rules out.**
- Unbounded queues.
- A truncated or partial write.
- Reading guest memory or signalling NT objects from a callback.
- Interpolated or estimated positions.
- A latency value presented as measured.
- Silently dropped channels.
- One stream's Stop pausing another.
