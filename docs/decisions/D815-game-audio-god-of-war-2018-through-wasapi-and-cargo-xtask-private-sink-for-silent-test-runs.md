# D815. Game audio: God of War (2018) through WASAPI, and `cargo xtask private-sink` for test runs nobody hears

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** God of War (2018) plays its sound through minwine's
existing audio path: WASAPI in `mmdevapi.dll`, then the SDL audio
service on PipeWire (D467). It needed no new code. Test runs with sound
go to a private sink that only a recorder hears:

- `cargo xtask private-sink --dir DIR [--seconds N]` starts D470's owned
  PipeWire instance, which has null sinks, no hardware monitor and no
  D-Bus.
- It records the instance's default sink to `DIR/sink.wav` (32-bit float,
  stereo, 48000 Hz) and writes per-second levels to `DIR/stats.txt`.
- `DIR/env` gives the instance's runtime directory. A headless compositor
  started with the same `XDG_RUNTIME_DIR` shares it, so the game sees one
  runtime directory that holds both the compositor and the private
  PipeWire.

The user's own launches through the compatibility tool (D813) play on
the user's own audio, as under Proton. The entry point sets no audio
variable, and a test now checks that.

## God of War's audio path

What was observed, in runs a2 to a6 on 2026-12-11:

- The game's audio middleware is Wwise (its strings). `GoW.exe` imports no
  audio DLL. It names `XAudio2_9.dll`, `XAudio2_8.dll` and
  `XAudio2_7.dll`, and Wwise's XAudio2 error names.
- The private instance showed one stream, `GoW.exe` ("God of War",
  `Stream/Output/Audio`), linked to `minwine-test-sink`.
- **a4, with a guest DLL set lacking `xaudio2_9.dll`:** the per-second
  levels match a2, which had it. XAudio2 is not needed.
- **a5, lacking `mmdevapi.dll`:** silence for the whole run. The sound
  goes through mmdevapi. minwine's XAudio2 also plays through mmdevapi
  (D550), so this run alone does not tell the two apart.
- Every run logged a lookup miss for `dsound.dll!DirectSoundCreate`
  (`dsound.dll` is an absent DLL, D735). Its caller is not identified;
  Bink and Wwise both have DirectSound outputs. Nothing silent was heard
  where sound was expected.

Inferred, not observed: whether Wwise tries XAudio2 first and falls back
to WASAPI, or uses its WASAPI sink from the start. Both paths reach the
same mmdevapi.

## The recording (run a6)

`docs/m11-evidence/audio/gow-a6-stats.txt` has the excerpt:

| Phase | RMS L / R (dBFS) | Peak L / R (dBFS) |
|---|---|---|
| before the game's first sound (0 to 30 s) | silence | silence |
| main menu (64 to 86 s) | -42.1 / -41.9 | -26.4 / -26.4 |
| opening cutscene (92 to 146 s) | -37.6 / -37.0 | -16.5 / -15.8 |
| gameplay, axe swings (147 to 185 s) | -29.4 / -28.7 | -4.0 / -4.0 |

- **Format:** the file is 188.05 s, 2 channels, 48000 Hz.
- **Not noise:**
  - the level follows the game's events: the per-second peaks reach
    -4 dBFS in the seconds of the axe hits (148, 152, 155, 156);
  - the channels are correlated (0.39 on the menu, 0.85 in gameplay).
    Independent noise would be near 0.
- **Underruns:**
  - no run of exact zeros of 5 ms or longer between the first second of
    sound and 185 s;
  - no xrun or underrun line in the game's log or the instance's logs.
- **Latency:** not measured.

## Nothing reached the user

- **Its own instance:** D470's instance runs from its own runtime,
  configuration, state and data directories under `DIR/pw`.
  WirePlumber has every hardware monitor and D-Bus off, so the instance
  has no device that could play.
- **The game is pointed only at the instance:** the game joins it through
  `XDG_RUNTIME_DIR` and `PIPEWIRE_RUNTIME_DIR`, with `PULSE_SERVER` at a
  missing socket. The user's socket (`$XDG_RUNTIME_DIR/pipewire-0` of the
  session) is never named.
- **A read-only watch of the user's PipeWire** during run a6, through the
  session's own environment:
  - `pw-dump` before and after;
  - `pw-mon` for the whole run.
- **What the watch saw:**
  - The before and after client lists differ only by `pw-mon` itself.
  - After its initial listing, `pw-mon` saw no client but the closing
    `pw-dump`.
  - No minwine, GoW, recorder, `pipewire` or `wireplumber` process of the
    run appeared as a client. The `pipewire` and `wireplumber` clients in
    the listing are the session's own, present before the run.

## Silence by default stays where it was

- **`minwine run`** uses the user's audio (D467) and is unchanged.
- **The test helpers** under `target/gow-work` stay silent unless the run
  asks for the private sink (`MINWINE_AUDIO_ENV=<DIR/env>` in
  `launch.sh`):
  - `launch.sh` and `launch-compat.sh` keep their silent default;
  - the helpers are not committed.
- **minwine sets SDL's PipeWire driver itself** (D467), so a
  private-sink run must leave `SDL_AUDIO_DRIVER` unset. A run that set it
  logged `restriction audio-unavailable: SDL_SetHint failed`.

## Rules out

- Playing a test run's sound on the user's devices, or joining the
  user's PipeWire session.
- A PipeWire instance with a hardware monitor for tests (D470).

## Files

- `xtask/src/privatesink.rs` (new), `xtask/src/main.rs`.
- `crates/cli/src/compat.rs` (the test that the entry point leaves audio
  alone).
- Evidence: `docs/m11-evidence/audio/README.md`,
  `docs/m11-evidence/audio/gow-a6-stats.txt`.
