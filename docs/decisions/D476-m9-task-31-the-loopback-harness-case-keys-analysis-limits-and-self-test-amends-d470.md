# D476. M9 Task 31: the loopback harness: case keys, analysis limits and the self-test (amends D470)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D491, D495, D559, D1420
- **Superseded by:** —

**Decision.** Task 31 slice 5 built D470's owned PipeWire instance, the
recorder, the injector and the analysis in `xtask`. D470 left the figures
and the case grammar to the implementation. This entry records them.
Everything else stands as D470 says.

**1. The profile's outcomes.** `m9-check --profile audio-loopback` reports,
before any guest case:
- `host:pipewire-instance`: the instance came up, stopped on SIGTERM and
  left no process behind;
- `host:analyser-smoke`: the self-test of item 5;
- `host:sys/sdl_audio` and `host:platform/sdl_audio`: the real-SDL tests,
  each passing only with exit 0 and its `sdl_audio: ok` line, so a skip is
  never a pass.

Each is release-required. No guest case declares the profile yet (Task 31
slice 6 adds `m9_audio_service`), so an empty case list is not an error
here, unlike the other profiles.

**2. The instance.**
- *Tools.* `pipewire`, `wireplumber`, `pw-cli`, `pw-record`, `pw-cat` and
  `wpctl` must all be on `PATH`. If one is missing, every outcome is
  `skip-feature-absent`. They ship together, so this only widens D470's
  rule to the tools the harness also calls.
- *Where.* The instance lives in `pw/` under the profile's output folder:
  `run` (mode 0700), `config`, `state` and `data`.
- *One per step.* The self-test, each real-SDL test and the guest cases
  each get a fresh instance. WirePlumber remembers a configured default by
  node name in its state. In one shared instance, the `sys` test's
  `wpctl set-default` of its hotplug sink made the `platform` test's
  hotplug sink, of the same name, the default as soon as it appeared, and
  that test failed. A fresh instance costs about 60 ms.
- *Socket limit.* The limit is 108 bytes including the final NUL, so the
  path of `run/pipewire-0-manager` may have at most 107 bytes.
- *Start.* `pipewire` and `wireplumber` each start in a process group of
  their own. WirePlumber starts once the `pipewire-0` socket exists.
- *Ready.* `pw-cli ls Node` must list the node names `minwine-test-sink`,
  `minwine-mic-feed` and `minwine-test-mic`. PipeWire itself creates those
  nodes, so WirePlumber's policy is also awaited:
  `wpctl inspect @DEFAULT_AUDIO_SINK@` must name `minwine-test-sink`, and
  `@DEFAULT_AUDIO_SOURCE@` must name `minwine-test-mic`. The 15 s cover
  everything from the start.
- *Not ready.* Every outcome is an `error` that says why. The logs are
  still copied.
- *Logs.* `<step>-pipewire.log` and `<step>-wireplumber.log` go to the
  profile's `logs/`.
- *Leaks.* A process still in either group after the stop is killed by its
  exact PID and fails `host:pipewire-instance`.

**3. Case keys** (`case.txt`, parsed in `xtask/src/oracle.rs`):
- `audio-record-ms = <ms>`: how long the recorder runs, from the case
  clock (below). The harness adds a 1000 ms margin. At most 60000.
- `audio-tone = <left|right> <Hz> <peak> <ms> <from>..<to>`: the tone
  expected on one channel. `<peak>` is the linear peak, above 0 and at most
  1. `<ms>` is its duration, at least 100. `<from>..<to>` is the window, in
  ms on the case clock, where it must start.
- `audio-inject = <left|right> <Hz> <peak> <ms> <offset>`: a tone played
  into `minwine mic feed`, starting `<offset>` ms after the case clock.

The rules:
- These keys need `audio-loopback` in `profiles`.
- Each key names a channel at most once.
- `audio-tone` needs `audio-record-ms`, and the latest end
  (`<to> + <ms>`) must fit in it.
- Two expected tones must differ in frequency by more than 2 %, so a
  swap is visible.
- The frequency must be from 20 Hz to 20000 Hz.
- A channel with no `audio-tone` must be silent for the whole capture,
  but only when the case declares some `audio-tone`.

**4. The run of a case.** The case clock starts when the recorder is
spawned, just before minwine. The injector waits on its own thread until
its offset, then plays. The recorder is stopped once the case has ended and
the recording time plus the margin has passed. Each tool runs in a process
group of its own and is stopped by its exact PID: SIGTERM, then SIGKILL
after 5 s. The generated injection file ends with 200 ms of silence. The
spike showed that `pw-cat` exits before its last quantum is played (448 of
24000 frames were lost), so only that silence is cut.

**5. The analysis** (48000 Hz, F32 stereo, per channel):
- *Segmentation.* RMS over windows of 1 ms or one period of the tone,
  whichever is longer. A window is active at a quarter of the tone's RMS.
  The tone runs from the first sample at or above a tenth of its peak in
  the first active window, to the last such sample in the last one.
- *Start.* The onset must fall in the declared window.
- *Duration.* The duration must be within one SDL device buffer of the
  declared one. That buffer is 1024 frames at 44100 Hz, the smallest rate
  SDL reported in slice 1, so the limit is 1115 frames at 48000 Hz.
- *Frequency.* The rising zero crossings give an estimate. A Goertzel scan
  of ±1 % around that estimate, in steps of a twentieth of a bin, refines
  it. The result must be within 0.5 % of the declared frequency.
- *Amplitude.* The peak is measured 10 ms inside each end, because a
  resampler may ring at the edges. It must be within 0.25 dB.
- *Swap.* With two tones, a channel with more Goertzel power at the other
  channel's frequency than at its own fails as swapped. When that
  happens, no other check is made on that channel.
- *Silence.* Outside the tone, with 5 ms kept clear at each edge, every
  sample must be below 0.001 (-60 dBFS).
- *Gaps.* Inside the tone, a run of samples below a tenth of the peak that
  is longer than an eighth of a period (at least 3 samples) is a gap. A
  sine's own zero crossings stay shorter than that.
- *Output.* A passing channel prints `left 1000 Hz: ok`. A failing one
  prints the relation that broke, such as `left 1000 Hz: frequency off by
  +10.00 % (limit 0.5 %)`. Passing lines go in the result's
  `audio_checks`. Failing lines are details and fail the case.

**6. The self-test** (`host:analyser-smoke`), inside the instance:
- `pw-cat` plays a two-tone stereo signal into `minwine test sink`:
  1000 Hz at 0.5 on the left, 1500 Hz at 0.25 on the right, for 500 ms.
  The recorder captures it, and the analysis must pass.
- The same signal with its channels swapped must fail as a swap on both
  channels.
- The injector plays the tone into `minwine mic feed`. `pw-record` on
  `minwine test mic` must capture it at its offset, so the injection path
  is checked as well.

**7. Evidence.** The captures, the generated signals and `SHA256SUMS` go to
`target/m9/task-31/loopback/`, which is replaced on each run. So does
`delay.txt`. It holds the time from the player's spawn to the tone's onset
in the capture. The capture's time origin is taken as the moment its file
first had data, less the frames that data held. The figure includes
`pw-cat`'s own start, and onsets fall on the graph's 1024-frame quantum,
so it moves in steps of about 21 ms. It is evidence only. `results.json` stays deterministic: it holds no hashes of captures
and no times.

**Rules out.**
- A skipped real-SDL test counted as a pass.
- Measuring a tone's peak at its edges.
- A guest case judged on a capture that the code under test made.
