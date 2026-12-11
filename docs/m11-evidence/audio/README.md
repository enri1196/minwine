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
