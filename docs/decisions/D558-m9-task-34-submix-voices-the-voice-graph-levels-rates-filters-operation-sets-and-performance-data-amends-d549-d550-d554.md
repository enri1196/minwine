# D558. M9 Task 34: submix voices, the voice graph, levels, rates, filters, operation sets and performance data (amends D549, D550, D554)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D561
- **Superseded by:** —

**Decision.** Slice 4 replaces slice 3's interim answers for the voice API
(not effects, XAPOs, CreateAudioReverb/VolumeMeter/CreateFX and X3DAudio,
slice 5, nor device loss and stress, slice 6) with the rules below. Each
rule names its source: r1 (`docs/m9-evidence/task34-xaudio2-probe-r1-windows/`,
D554), Microsoft's documentation, or, where neither answers, FAudio's
behaviour with a **to check** and the probe family that will check it.
Every refusal is `XAUDIO2_E_INVALID_CALL` unless named otherwise, and is
made by the facade before FAudio is called (FAudio checks little, asserts
on some bad arguments and queues deferred calls unchecked). Recorded before
the code of slice 4.

**1. Submix voices** (CreateSubmixVoice; IXAudio2SubmixVoice is
IXAudio2Voice's 19 slots). In order: a NULL out; a call from a callback
(documented); flags other than `XAUDIO2_VOICE_USEFILTER` (documented; r1
`submix-nopitch`); channels outside 1 to 64 (r1 `submix-ch0`, `-ch65`); a
rate outside 1000 to 200000 (r1 `submix-rate999`, `-rate200001`), then
rounded to the nearest multiple of 100 as a mastering voice's (r1
`submix-rate44101` reads back 44100); the send list (item 2) with the
stage rule; an effect chain with effects `E_NOTIMPL` and `restriction
xaudio2-effects absent` until slice 5. Any `ProcessingStage` (r1
`submix-stage-1`, `-max`). A submix starts started (documented) and FAudio
counts it in ActiveSubmixVoiceCount (r1 `life-counts-start active-submix=1`).
GetVoiceDetails gives its flags, channels and rounded rate.

**2. Send lists** (CreateSourceVoice, CreateSubmixVoice, SetOutputVoices).
NULL: the mastering voice (documented); `SendCount` 0: none (r1
`src-send-none`, `par-outputs-none`); a NULL `pSends` with a count (r1
`src-send-null-list`); each target must be a submix or the mastering voice
of the same engine: a source voice (r1 `src-send-source`,
`par-outputs-to-source`), the voice itself (r1 `par-outputs-self`) and
another engine's voice are refused (Windows faults on the last, r1
`src-send-other-engine`; D554 item 7's recorded difference); a target twice
(r1 `src-send-twice`); a send flag other than `XAUDIO2_SEND_USEFILTER` (r1
`src-send-badflag`); targets of different input rates ("All of the voices
in a send list must have the same input sample rate", SetOutputVoices'
documentation); from a submix, a submix target of a lower or equal
`ProcessingStage` ("A submix voice cannot send to another submix voice
with a lower or equal ProcessingStage value", CreateSubmixVoice's
documentation; r1 `par-outputs-submix-to-submix-same-stage`,
`par-outputs-cycle`); from a `XAUDIO2_VOICE_NOSRC` source, a target whose
rate is not the source's (D554 item 7's NOSRC rule applied to every
target: **to check**, family `graph`). SetOutputVoices: the mastering
voice's is refused (r1 `par-master-outputs`), a call from a callback is
refused (documented), and it replaces every matrix with the default and
forgets the output filters and the matrices set before (documented).
minwine gives FAudio explicit lists (NULL becomes the mastering voice), and
`sys::faudio` keeps every target alive while a voice sends to it.

**3. Lifetime.** DestroyVoice of a submix or the mastering voice that some
voice sends to returns and does nothing; the voice stays usable (r1
`life-destroy-send-target`, `life-target-setvolume 0x0`,
`life-destroy-master-with-voices`). A mastering voice is destroyed only
when no other voice of its engine exists (documented, slice 3). From a
callback, a source or submix voice's destruction is deferred to the end of
the pass (D550 item 7).

**4. Levels.**
- SetVolume on every voice kind, the mastering voice's included (r1
  `par-master-volume 0x0`), within ±2^24 (r1 `par-volume-*`); GetVolume
  gives the volume most recently set, committed or not (documented; r1
  `op-volume-before-commit`).
- SetChannelVolumes: a count other than the voice's channels or a NULL
  array is refused (r1 `par-chvol-*`); a level beyond ±2^24 is refused
  (as SetVolume; **to check**, family `matrix`); on the mastering voice
  refused (FAudio's answer; **to check**). GetChannelVolumes gives the
  levels most recently set (documented, "always returns the volumes most
  recently set"), 1.0 each before any; a wrong count writes nothing.
- SetOutputMatrix: a NULL destination means the voice's only send, and is
  refused when it has none or several (r1 `par-matrix-null-dest`;
  documented); a destination that is not a send (r1 `par-matrix-not-a-send`),
  `SourceChannels` other than the voice's channels (r1
  `par-matrix-wrong-src`), `DestinationChannels` other than the target's
  (r1 `par-matrix-wrong-dst`), a NULL matrix, a level beyond ±2^24 (**to
  check**) and the mastering voice (no sends) are refused. GetOutputMatrix
  gives the levels most recently set for that destination (documented:
  "always returns the levels most recently set"; r1 `par-matrix-get-0
  0.500000`); before any, the matrix in effect, which is FAudio's default;
  wrong counts or a destination that is not a send write nothing.
- The default matrices are FAudio's (`FAudio_INTERNAL_SetDefaultMatrix`;
  mono to stereo 1.0 and 1.0, stereo to stereo the identity, D553). Neither
  r1 nor Microsoft's documentation gives Windows' defaults (r1 read the
  matrix only after setting it): **to check**, family `matrix` prints the
  defaults for 1→2, 2→2, 1→6, 2→6, 6→2 and 2→1. A difference would be a
  later entry, with FAudio's matrix then replaced by an explicit
  SetOutputMatrix at creation.

**5. Rates.**
- SetFrequencyRatio clamps to [1/1024, MaxFrequencyRatio] and answers S_OK
  (r1 `par-ratio-*`, D554 item 10); NaN is refused (**to check**); a
  NOPITCH voice's call is refused (slice 3).
- GetFrequencyRatio gives the ratio in effect at the end of the last
  engine pass, not the one most recently set: the documentation says the
  actual ratio changes only the next time the engine runs, and r1 shows it
  (`par-ratio-2-get 1.000000` right after a ratio of 2 with
  `XAUDIO2_COMMIT_NOW`; `op-ratio-before-commit 1.000000`, then 1.5 after
  the commit). FAudio applies a `COMMIT_NOW` ratio at once, so the runtime
  keeps each source voice's ratio as read after each pass and answers that.
- SetSourceSampleRate: a rate outside 1000 to 200000 is refused (r1
  `par-srcrate-0`, `-300000`); with buffers queued it is refused (FAudio's
  rule for XAudio2 2.8 and later; **to check**, family `graph`); on a
  NOSRC voice a rate other than its sends' is refused (**to check**);
  GetVoiceDetails then gives the new rate (r1 `par-srcrate-44100-details`).

**6. Filters.**
- SetFilterParameters on a voice without `XAUDIO2_VOICE_USEFILTER` (the
  mastering voice included) is refused (r1 `par-filter-nouse`); types 0 to
  5 (r1 `par-filter-type-5` accepted, `-type-6` refused), `Frequency` 0 to
  1 (r1 `-freq-max`, `-freq-over`, `-freq-neg`), `OneOverQ` above 0 up to
  1.5 (r1 `-q-0`, `-q-max`, `-q-over`).
- XAudio2 2.9's one-pole types (`LowPassOnePoleFilter` 4,
  `HighPassOnePoleFilter` 5) are accepted and reported back, and FAudio is
  given its two-pole low-pass (0) or high-pass (2) at the same `Frequency`
  with `OneOverQ` 1.0: FAudio's filter has four types and indexes its
  state by the type, so 4 and 5 must never reach it. The sound differs
  from Windows' one-pole filters: a recorded difference.
- GetFilterParameters without `USEFILTER` writes nothing (r1
  `par-filter-get-nouse`); with it, the parameters in effect (documented:
  "always returns this voice's actual current filter parameters"), which
  are FAudio's (applied at once for `COMMIT_NOW`, at the commit's pass
  otherwise), with the one-pole type given back when FAudio holds its
  mapping. r1's `par-filter-get 4 1.000000 1.000000` after the sets of the
  `params` family matches none of the parameters set and is not explained:
  **to check**, family `filter` prints GetFilterParameters after each set
  and after a pass.
- SetOutputFilterParameters: the destination as SetOutputMatrix's; a send
  without `XAUDIO2_SEND_USEFILTER` is refused (r1 `par-outfilter-nouse`);
  the limits and one-pole mapping as SetFilterParameters.
  GetOutputFilterParameters writes the parameters in effect, nothing for a
  send without the flag.

**7. Operation sets.** Every method with an `OperationSet` (SetVolume,
SetChannelVolumes, SetOutputMatrix, SetFilterParameters,
SetOutputFilterParameters, Start, Stop, ExitLoop, SetFrequencyRatio) is
checked when it is called, then given to FAudio with its set: FAudio's
`FAudio_operationset.c` queues it until CommitChanges commits its set (or
`XAUDIO2_COMMIT_ALL`) and applies it at the next pass. FAudio queues only
while its engine is "active" and its `FAudio_StopEngine` commits and
applies every pending set; XAudio2's documentation says a deferred call
takes effect at its CommitChanges and nothing about StopEngine, so
minwine's StopEngine no longer calls `FAudio_StopEngine`: it ends the
passes (the engine thread runs none while stopped, as before) and leaves
FAudio active, so a set made while stopped stays pending until committed
and applied at the first pass after StartEngine. Whether Windows'
StopEngine commits pending sets stays **to check** (D554 item 10; family
`graph` prints GetFrequencyRatio after a set, StopEngine, StartEngine and a
pass). r1's `opsets` answers hold: `XAUDIO2_INVALID_OPSET` refused for a
method and for CommitChanges; a set whose voice was destroyed commits with
S_OK (FAudio drops a destroyed voice's pending calls).

**8. GetPerformanceData** (XAUDIO2_PERFORMANCE_DATA, 64 bytes, the same
layout as FAudioPerformanceData). NULL: nothing written, no fault (r1
`perf-null ok`). The fields:
- `ActiveSourceVoiceCount`, `TotalSourceVoiceCount`,
  `ActiveSubmixVoiceCount`: FAudio's (started sources, all sources, all
  submixes; r1 `perf-*-src`, `life-counts-*`).
- `ActiveResamplerCount`: started source voices whose rate differs from
  their sends' rate or whose ratio in effect is not 1, plus submixes whose
  rate differs from their sends' (r1 `perf-resamplers 1` for one 44100 Hz
  source; the rest **to check**, family `perf2`).
- `ActiveMatrixMixCount`: the sends of started source voices and of submix
  voices (r1 `perf-matrix-mix 1`; **to check**, `perf2`).
- `CurrentLatencyInSamples`: the engine's endpoint buffer in frames at the
  mastering rate, as `IAudioClient::GetBufferSize` gives it (four quanta
  asked for, D554 item 10; 2230 frames at 48000 Hz under the
  `audio-loopback` profile), where Windows gave 2076: a recorded difference
  (minwine gives the buffer, not a measured latency).
- `AudioCyclesSinceLastQuery`, `TotalCyclesSinceLastQuery`,
  `MinimumCyclesPerQuantum`, `MaximumCyclesPerQuantum`: minwine cannot give
  CPU cycles to the program (no cycle counter in the runtime's contract);
  they are nanoseconds (a 1 GHz clock): the time spent in passes since the
  last query, the time since the last query, and the shortest and longest
  pass since the last query. Nonzero once passes ran, as r1's; a recorded
  difference in unit.
- `MemoryUsageInBytes`: the runtime's estimate (the pass buffers and each
  voice's quantum of float samples per channel); FAudio's own allocations
  are not counted: a recorded difference (r1 only shows it nonzero).
- `GlitchesSinceEngineStarted`: the passes the engine thread found its
  endpoint buffer empty at, while running (r1 0).
- `ActiveXmaSourceVoices`, `ActiveXmaStreams`: 0 (no XMA, D554 item 7).

**9. SetDebugConfiguration** is accepted and ignored, NULL included (r1
`debug-config`, `debug-config-null`). FAudio's Release build defines
`FAUDIO_DISABLE_DEBUGCONFIGURATION` (D553), which compiles
`FAudio_SetDebugConfiguration`'s body out, so passing it to FAudio would do
nothing either; minwine does not call it.

**10. Source voices.** Discontinuity, ExitLoop, GetState and
SubmitSourceBuffer's loops and play regions as slice 3 (D554 item 8), with
D556's MS-ADPCM. XAudio2_VOICE_STATE's flags as slice 3.

**Probe families** added for the next native run (after the existing
families, whose keys are unchanged; kept short, silent and bounded):
`adpcm2` (D556), `com` (D557), `matrix` (default matrices, level limits of
SetChannelVolumes and SetOutputMatrix, the mastering voice's
SetChannelVolumes), `filter` (GetFilterParameters after each set and after
a pass, one-pole types, output filters with and without the send flag),
`graph` (send lists of mixed rates, a NOSRC source to a submix of another
rate, a submix to a lower stage, SetSourceSampleRate with buffers queued
and on a NOSRC voice, StopEngine with a pending set), `perf2` (resampler
and matrix counts for a 48000 Hz source at ratio 1 and 2, a submix, and a
stopped source).

**What this rules out.**
- FAudio given a filter type above 3, a deferred call minwine did not
  check, or a send to a voice that can be freed while it is a target.
- StopEngine applying pending operation sets.
- Get* answers that mix up "most recently set" (GetVolume,
  GetChannelVolumes, GetOutputMatrix) with "in effect" (GetFrequencyRatio,
  GetFilterParameters, GetOutputFilterParameters).
