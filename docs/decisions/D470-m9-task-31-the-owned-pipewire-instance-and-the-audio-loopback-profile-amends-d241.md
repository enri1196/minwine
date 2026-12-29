# D470. M9 Task 31: the owned PipeWire instance and the audio-loopback profile (amends D241)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D476, D1600
- **Superseded by:** —

**Decision.** `cargo xtask m9-check --profile audio-loopback` starts its
own PipeWire and WirePlumber, with no flag (D466 item 3), in an isolated
environment that has:
- a null sink, `minwine test sink`;
- a virtual microphone, `minwine test mic`, fed through a loopback from a
  second null sink, `minwine mic feed`;
- no hardware access and no D-Bus.

The profile's cases run with `XDG_RUNTIME_DIR` pointing at that
environment. An independent recorder captures the sink's monitor, and
`xtask` analyses the samples. An independent player feeds the microphone.
When `pipewire` or `wireplumber` is missing, the profile is
`skip-feature-absent`. When either is present but does not come up, the
profile is an `error`, never a pass. This amends D241's sentence
"`audio-loopback` stays absent until an owned PipeWire instance exists"
and its rule against starting an audio sink without a flag. That rule
still holds for the user's own session, which the instance never joins.

**The environment** (proven by the Task 31 spike, 2026-11-27):
- *Directories.* A fresh runtime directory (mode 0700) and fresh config,
  state and data directories under the profile's output folder.
  `XDG_RUNTIME_DIR`, `PIPEWIRE_RUNTIME_DIR`, `XDG_CONFIG_HOME`,
  `XDG_STATE_HOME` and `XDG_DATA_HOME` point at them.
- *Environment cleared.* `DBUS_SESSION_BUS_ADDRESS`, `PULSE_SERVER`,
  `PIPEWIRE_REMOTE`, `WAYLAND_DISPLAY`, `WAYLAND_SOCKET` and `DISPLAY` are
  removed.
- *Socket path length.* A Unix socket path must fit in 108 bytes, a limit
  the spike hit in a long scratch path. When the runtime directory's
  `pipewire-0-manager` path would not fit, the profile is an `error` that
  names the limit. It does not move silently somewhere else.
- *PipeWire configuration.* A `pipewire.conf.d` fragment adds the two null
  sinks as `support.null-audio-sink` adapters (48000 Hz, FL FR). It also
  adds the microphone loopback with `libpipewire-module-loopback`, which
  replaces the spike's `pw-loopback` process.
- *WirePlumber configuration.* A `wireplumber.conf.d` profile fragment
  turns off `monitor.alsa`, `monitor.alsa-midi`, `monitor.bluez`,
  `monitor.bluez-midi`, `monitor.v4l2`, `monitor.libcamera`,
  `support.dbus`, `support.reserve-device`, `support.logind` and
  `monitor.bluez.seat-monitoring`. No sound card is opened, and no device is
  reserved from the user's session.
- *Ready check.* Both nodes and the microphone must be listed by `pw-cli`
  within 15 s.
- *Stop.* Each process is stopped by its exact PID: SIGTERM, then SIGKILL
  after 5 s. A process left behind is a leak, as in D241's conformance
  rule. The directories are removed after the logs are copied.

**Recording and injecting.**
- *Recording.* `pw-record --raw` with `stream.capture.sink=true`, targeting
  `minwine test sink`, records 32-bit float stereo at 48000 Hz for the
  case's declared duration plus a margin.
- *Injecting.* `pw-cat -p --raw` plays a generated tone into
  `minwine mic feed` at a declared offset.
- *Declared in `case.txt`.* Each case declares its expected tones and the
  tone to inject; the grammar is added to `xtask/src/oracle.rs` with the
  implementation.
- *Analysis.* Safe Rust in `xtask` with no new dependency (D10). It
  segments the capture by RMS and checks each channel separately:
  - frequency (Goertzel, within 0.5 %);
  - peak amplitude (within 0.25 dB);
  - which tone is on which channel: cases use a different frequency per
    channel, so a swap fails;
  - tone duration (within one SDL device buffer);
  - silence around the tone;
  - no gaps inside it, which catches underflows that the service failed
    to count.

  The guest's own captured samples are checked by the guest program itself
  against the injected tone. The case prints only relations ("left 1000
  Hz: ok"), as D241 requires.
- *Evidence.* The raw captures stay under `target/m9/task-31/` with their
  SHA-256 and are not committed. The delay from a write to its arrival at
  the monitor is measured and recorded as evidence only. It is never an API
  answer (D468).

**Host tests on real SDL.** The SDL-backed audio tests in `sys` and
`platform` are skipped unless `MINWINE_AUDIO_LOOPBACK` names an owned
environment. The `audio-loopback` profile sets it and runs those tests
inside the environment, before the guest cases. `unit-mock` keeps running
the mock-backend tests only. The tests check:
- enumeration;
- open, write, read, stop, reset and close;
- underflow counts;
- hotplug of a third null sink created and destroyed with `pw-cli`;
- a default change (`wpctl set-default`), and loss of a fixed endpoint.

**Rules out.**
- Any test touching the user's PipeWire session, sound cards or Bluetooth.
- A capture made by the code under test counted as independent evidence.
- A missing or broken instance reported as a pass.
- Committing raw captures.
- `pkill` or process-name matching to stop the instance.
