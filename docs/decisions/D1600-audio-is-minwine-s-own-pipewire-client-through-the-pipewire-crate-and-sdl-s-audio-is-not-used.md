# D1600. Audio is minwine's own PipeWire client, through the `pipewire` crate, and SDL's audio is not used

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The host audio service talks to PipeWire itself, through the
`pipewire` crate 0.10.1 (pipewire-rs), in `crates/sys/src/audio.rs`. The
backend on SDL3's audio is removed, and the pinned SDL is built without its
PipeWire driver. SDL stays for windows, input and gamepads. The user decided
this on 2026-12-28 ("Use pipewire-rs 0.10.1 and build a full backend to
remove the one from SDL3"), knowing that the crate links `libpipewire` and
needs libclang to build. It replaces the user's answer of 2026-11-27 in D466
item 2 that SDL is minwine's only audio dependency.

Nothing above `platform` changes for programs: operation 114, its records,
the format codes, the stream rules of D468 and the endpoint GUIDs' rule
(D466, D472) stay.

## How it works

- **One thread owns PipeWire.** `minwine-audio` holds the connection, the
  registry, the default metadata and every stream, and runs PipeWire's loop.
  PipeWire's callbacks only put what happened in an inbox; the thread acts
  on it between two turns of the loop. The original main thread no longer
  has an audio part of SDL's to pump: it drains owned records, as before
  (D467).
- **Samples do not cross that thread.** Each stream has a single-producer,
  single-consumer byte ring. A guest thread writes or reads it under the
  stream's lock. PipeWire's realtime thread takes no lock: its process
  callback touches the ring, atomics and the stream's eventfd only (D467's
  rule for SDL's callback). The relay on that eventfd (D469) is unchanged,
  and io_uring has no other part in audio.
- **Fixed 10 ms periods.** Each callback moves exactly one period, a
  hundredth of the stream's rate rounded up, whatever cycle the graph runs
  at. The endpoint table reports the same 10 ms as the device buffer, so
  D939's engine period holds without SDL's hint, and also when another
  program forces the graph to another cycle. Then the callbacks come at the
  right rate but in groups: measured, up to 3 together at a 1024-frame cycle
  and 5 at 2048, with no underflow of a stream that is kept fed.
- **PipeWire converts.** A stream is opened in the guest's own format, rate
  and speaker positions. Each speaker has its PipeWire position, where D468
  used SDL's channel map. The set of accepted masks and formats is the one
  SDL had.
- **Fixed and following streams.** A fixed stream names its node in
  `target.object` and sets `node.dont-reconnect`, which was D497's patch to
  SDL. A following stream names no target, and the session manager moves it
  when the default changes.
- **Endpoints.** The registry's `Audio/Sink`, `Audio/Source` and
  `Audio/Source/Virtual` nodes, by description, with the defaults from
  PipeWire's `default` metadata. Instances are minwine's own numbers in
  order of arrival, never PipeWire ids.
- **No flush.** The ring holds nothing back, so padding reaches 0 by itself
  and D473 item 2's flush is gone. Underflow counts and `silent_frames` are
  now both exact.
- **Release.** D531's drain stays: what PipeWire has taken plays after the
  guest's `Release`.
- **Idle.** A stopped stream's node keeps running, silent, for 1 s and is
  then set inactive, so Stop followed by Start does not wait for the device
  and a stopped program does not keep it awake.

## When PipeWire is missing or goes

- There is no fallback to another driver, as in D467. A failed start logs
  `restriction audio-unavailable: <error>` once.
- When the connection breaks later, every stream is invalidated
  (`AUDCLNT_E_DEVICE_INVALIDATED`), every endpoint goes, and the next audio
  call logs `restriction audio-unavailable: PipeWire went away: <error>`
  once. minwine does not reconnect: the program has no sound until it is
  started again.
- `PIPEWIRE_REMOTE` naming no server turns minwine's sound off. The target
  runner already sets it for a silent run; `SDL_AUDIODRIVER=dummy` stays
  there for an SDL that a program or Proton brings.

## What it costs

- **A load-time library.** `libpipewire-0.3.so.0` is in the binaries'
  `NEEDED`, where SDL opened it at run time. minwine does not start on a
  system without it, even with no sound wanted, and `minwine doctor` cannot
  report that case. `cargo xtask package` allows this one name (amends
  D823), and the package's README says so.
- **A build-time libclang.** `pipewire-sys` and `libspa-sys` run bindgen over
  the system's PipeWire headers. FFmpeg's bindings already needed libclang
  (D1007). `.cargo/config.toml` names the headers' usual folders, because
  `PKG_CONFIG_LIBDIR` is set to the pinned SDL's.
- **22 crates** in `Cargo.lock` (`docs/dependencies.md` §1o).

## Names that changed

- The doctor's check `sdl.audio.pipewire` is `audio.pipewire` (D226), and
  the `audio-pipewire` profile no longer needs `sdl.version`.
- The real-PipeWire tests are `pipewire_audio` in `sys` and `platform`
  (`sdl_audio` before).
- `sdl-build` sets `SDL_PIPEWIRE=OFF` and applies two patches. SDL's audio
  part stays in the library with its dummy driver, which FAudio's own tests
  use (D553).

## Checks

Run on 2026-12-28 in a container (Linux 6.18, PipeWire 1.0.5, WirePlumber
0.4.17), in owned PipeWire instances only. The harness is written for
WirePlumber 0.5 and a newer `pw-cat`, so wrappers outside the repository
supplied their older equivalents. The development host (PipeWire 1.6) has
not run this backend yet, and no physical device has been tried.

The last tone of `m9_wasapi_activate` and `m11_wow64_wasapi_activate` may
now start from 6000 ms. The program plays it 500 ms after it sees the
default return, which the hotplug sink's removal at 6000 ms causes, so the
old window opened exactly when the tone was due. Runs put it between 6493
and 6539 ms.

## Rules out

- SDL audio calls anywhere in minwine.
- A second audio backend, or a fallback to ALSA or PulseAudio.
- PipeWire objects, ids or pointers outside `sys`.
- A lock, an allocation or a log line in the process callback.
