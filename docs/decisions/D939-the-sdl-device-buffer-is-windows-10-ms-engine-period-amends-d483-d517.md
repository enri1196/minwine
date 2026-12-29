# D939. The SDL device buffer is Windows' 10 ms engine period (amends D483, D517)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1600
- **Superseded by:** —

**Decision.** minwine asks SDL for a device buffer of 480 sample frames:
10 ms at 48000 Hz, Windows' default shared-mode engine period at its
default mix rate. `Owner::start_audio` sets
`SDL_HINT_AUDIO_DEVICE_SAMPLE_FRAMES` to 480 before SDL lists any device
(`sys::sdl::audio::DEVICE_SAMPLE_FRAMES`). D483 item 5's rule is
unchanged: mmdevapi's engine period is SDL's device buffer. So
GetDevicePeriod now answers 100000 (10 ms), WASAPI's event comes every
10 ms, and the smallest buffer is 960 frames. The fallback period, when
SDL reports no device format, is 480 frames at the mix rate
(`wasapi::client::FALLBACK_BUFFER_FRAMES`, was 1024).

## Why

Clair Obscur: Expedition 33's sound crackled. Runs c1 to c5
(`docs/m11-evidence/audio/README.md`) showed the cause:

- The game plays through Unreal Engine 5's XAudio2 mixer, over its own
  copy of Microsoft's `xaudio2_9redist.dll`, which is a WASAPI client of
  minwine's mmdevapi.
- SDL's buffer was 1024 frames (SDL's own default at 48000 Hz), so
  minwine's engine period was 21.33 ms. Each event freed 1024 frames, and
  XAudio2 filled them with its 480-frame (10 ms) passes, back to back: 2
  passes after most events and 3 after one event in 7.5 (c3).
- A burst of 3 passes in under 0.3 ms took more from the game's source
  voices than Unreal's mixer had queued. Unreal then submitted its
  silent underrun buffer: 512 frames of exact zeros, 6.25 times a
  second, the rate of the 3-pass bursts (c1). Neither SDL nor PipeWire
  ran short (c1, c3).
- With a 480-frame buffer, each event frees one pass's worth and the
  recording has no zero run and no click (c4, c5).

Windows' figure is observed, not assumed. Native run r4 (D517) gave a
10 ms default period, 102 event wakes a second and 480 frames as
IAudioClient3's default period. D517 kept minwine's period at SDL's buffer
and left the buffer itself to operation 114's owner. This entry changes the
buffer, not the rule.

## Consequences

- The PipeWire stream asks for `node.latency` 480/48000. The graph then
  runs at a smaller quantum (480 for the game's node, 256 for the
  sink in the owned instance) while minwine plays. c4 had 2 xruns when
  the stream started and none after; c5 had none.
- The count is fixed, not a duration: a device SDL opens at another rate
  keeps 480 frames (10.9 ms at 44100 Hz, 5 ms at 96000 Hz). SDL's hint
  takes one number for every device, and mmdevapi reports what SDL took,
  so the figures stay consistent.
- `SDL_AUDIO_DEVICE_SAMPLE_FRAMES` in the environment still wins: SDL
  refuses a hint its variable sets, minwine ignores that refusal, and
  mmdevapi reports SDL's buffer as before.
- minwine's own `xaudio2_9.dll` fills the free space in whole quanta on
  each event (D550 item 2), so it should now make one pass per event too.
  That is inferred from its code; these runs used Microsoft's XAudio2.

## Rules out

- Pacing XAudio2 passes against a timer in minwine's `xaudio2_9.dll`.
  The game ran Microsoft's XAudio2, so that would not have fixed it, and
  any WASAPI client that fills per event saw the same bursts.
- Smoothing GetCurrentPadding between SDL callbacks. Windows' padding
  also moves one engine period at a time. The step was too large, not
  the steps themselves.

## Files

- `crates/sys/src/sdl/audio.rs`: the hint and `DEVICE_SAMPLE_FRAMES`,
  with a unit test.
- `crates/sys/tests/sdl_audio.rs`: the real-SDL test checks the listed
  and opened buffer (`audio-loopback` profile).
- `crates/wasapi/src/client.rs`, `crates/wasapi/src/client_tests.rs`: the
  fallback period and its tests.
- Evidence: `docs/m11-evidence/audio/README.md`, `clair-*.txt`,
  `clair-gaps.py`.
