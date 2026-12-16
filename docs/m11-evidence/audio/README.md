# Game audio evidence (D815)

Runs a1 to a7 took place on 2026-12-11, headless in the nested sway under
`target/gow-work`, with God of War (2018) under `minwine run --steam`
and the game folder read-only. No audio file is committed. The
recordings stay in `target/gow-work/audio/`.

| Run | Guest DLLs | Result |
|---|---|---|
| a1 | full set | `SDL_AUDIO_DRIVER` was set, so minwine's own driver hint failed (`audio-unavailable`); ended early |
| a2 | full set | sound from 34 s, through the menu, the cutscene and gameplay |
| a3 | full set | 100 s run to read the processes' mappings and thread names |
| a4 | without `xaudio2_9.dll` | the same sound as a2 |
| a5 | without `mmdevapi.dll` | silence |
| a6 | full set | the evidence run: `gow-a6-stats.txt`, and the isolation watch below |
| a7 | full set with D818's `dsound.dll` | sound from 25 s: the PlayStation Studios logo's Bink audio (25 to 33 s), then the game's from 34 s; `gow-a7-stats.txt`. The user's PipeWire had 10 clients before and 11 after (the extra one is `pw-mon`) |

## How a run is set up

1. `cargo xtask private-sink --dir target/gow-work/audio` starts D470's
   owned PipeWire instance and records `minwine-test-sink`.
2. sway starts with `XDG_RUNTIME_DIR` set to the instance's runtime
   directory.
3. The game runs through `launch.sh` with
   `MINWINE_AUDIO_ENV=target/gow-work/audio/env`.
4. The session's own PipeWire is watched read-only, with `pw-dump`
   before and after the run and `pw-mon` throughout.
5. Each process is stopped by the PID the launch recorded.

## Isolation, run a6

- **`pw-dump` of the user's PipeWire:**
  - before: 10 clients;
  - after: 11 clients. The extra one is `pw-mon`, the watch itself.
  - The client binaries both times: the session's `pipewire` and
    `wireplumber`, Steam, its web helper, the desktop's settings daemon,
    the portal, a desktop application, and the watch tools.
- **`pw-mon`:** after its initial listing, the only later events are the
  closing `pw-dump` client being added, changed and removed.
- No process of the run (minwine, GoW, the private `pipewire`,
  `wireplumber` and `pw-record`) appeared as a client of the user's
  PipeWire.

## Clair Obscur: Expedition 33 crackle (D939)

Runs c1 to c5 took place on 2026-12-16, headless in sway under
`target/clair-work`, with the game (Steam app 1903340) under
`minwine run --steam`, its sound in D470's owned PipeWire instance
(`cargo xtask private-sink`), 150 s each (70 s for c3). The game's audio is
Unreal Engine 5's `AudioMixerXAudio2` over the game's own Microsoft
`xaudio2_9redist.dll` (delay-loaded by `SandFall-Win64-Shipping.exe`),
which plays through minwine's mmdevapi.

| Run | Build | Result |
|---|---|---|
| c1 | cff82e30 | 784 runs of exactly 512 zero frames, every 7168 or 8192 frames, from the first sound to the end; 261 click candidates; PipeWire: 0 xruns, quantum 1024 (`clair-c1-*.txt`) |
| c2 | cff82e30 | process and thread survey only (no file) |
| c3 | cff82e30 with a temporary trace of SDL's callbacks and the stream's writes (not committed) | 3208 SDL callbacks, all with nothing missing; the client opened 4455 frames and wrote 480-frame packets, 2 after 2780 callbacks and 3 after 428 (one in 7.5) (`clair-c3-trace-summary.txt`) |
| c4 | as c3, with `SDL_AUDIO_DEVICE_SAMPLE_FRAMES=480` | 0 zero runs, 0 click candidates; one packet after each callback (one callback with two); the client opened 2088 frames; PipeWire: 2 xruns at the stream's start, none after (`clair-c4-*.txt`) |
| c5 | D939 (the hint set by minwine) | 0 zero runs, 0 click candidates; PipeWire: 0 xruns, quantum 480 (`clair-c5-*.txt`) |

- **Zero runs and clicks:** `clair-gaps.py` reads the recording (32-bit
  float stereo WAV) between its first and last non-zero frame. A zero run
  is a run of frames that are exactly 0 on both channels; a click
  candidate is a second difference over 0.02 and over 40 times the mean
  first difference of the 480 frames around it.
- **The rate.** c1 has 784 runs in 125.5 s of sound, 6.25 a second. c3 has
  428 three-packet callbacks in 3208 at 21.33 ms, also 6.25 a second.
- **No recording is committed.** They stay in `target/clair-work/audio*/`.
