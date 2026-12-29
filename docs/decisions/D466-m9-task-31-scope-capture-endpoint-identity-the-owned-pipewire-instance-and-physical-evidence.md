# D466. M9 Task 31: scope, capture, endpoint identity, the owned PipeWire instance and physical evidence

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D1600
- **Superseded by:** —

**Decision.** Task 31 builds the host audio service that Tasks 32 to 34
(WASAPI, waveOut, XAudio2 through FAudio) use. It exports no Windows
API; its one ledger row is the private `audio-service-bridge`. The service
plays and captures. It derives each endpoint's stable identity from the
name SDL reports. `m9-check --profile audio-loopback` starts a PipeWire
instance of its own whenever the profile runs. Task 31 closes on that
owned instance; real speakers and microphones are left to Tasks 32 to 34
and 48. The user chose these four answers on 2026-11-27, before any code.
There is no standing approval: each commit, push and download is asked
for in the chat.

**Context** (orientation on 2026-11-27, `master` at `e59fe61`):
- *The ledger* has no Windows export for Task 31, only
  `minwine-private audio-service-bridge` (`M9-private-new`). The validation
  matrix names the case `m9_audio_service` (format, timing, underrun)
  under the `audio-loopback` profile. Under D241 that profile stays absent
  until Task 31 owns a PipeWire instance.
- *The pinned SDL 3.4.20* is built with PipeWire on and PulseAudio off
  (`docs/dependencies.md`). Task 02 added `sys::sdl::probe_audio_pipewire`
  and the doctor check `sdl.audio.pipewire`. No other audio code exists.
- *A spike* (2026-11-27; host PipeWire 1.6.11 and WirePlumber 0.5.19; an
  isolated runtime directory, no D-Bus, every WirePlumber hardware monitor
  off; stopped by exact PID) showed the following:
  - a tone through a null sink is captured from the sink's monitor with the
    right frequency and per-channel amplitude;
  - the pinned SDL lists the null sink and a `pw-loopback` virtual source by
    their *descriptions*, and plays and captures through them;
  - SDL reported the device format as 44100 Hz while the PipeWire graph ran
    at 48000 Hz;
  - hotplug arrives as `AUDIO_DEVICE_ADDED`/`REMOVED` with new instance ids;
  - a change of default device gives no event: an opened default logical
    device migrates, with `FORMAT_CHANGED` only when the format differs;
  - the stream get-callback keeps asking after the queue is empty, so an
    underflow is visible there.

  The record is in Task 31's execution record.

**The user's answers (2026-11-27).**
1. *Capture.* The service records as well as plays. Recording is tested
   through a virtual microphone (`pw-loopback`) in the owned PipeWire
   instance, so Task 32's capture client builds on a tested path.
2. *Endpoint identity.* A stable endpoint GUID comes from the direction,
   the device name SDL reports and the device's occurrence among devices
   with that name. SDL remains minwine's only audio dependency, and no
   direct libpipewire link is added. A device whose description changes,
   for example through a locale change or a rename, becomes a new endpoint.
   That limit is documented, not hidden.
3. *The owned PipeWire instance* starts automatically whenever the
   `audio-loopback` profile runs. It never joins the user's session:
   - it has its own runtime directory;
   - it has a null sink and a virtual microphone only;
   - every hardware monitor is off and D-Bus is absent.

   D241's flag rule exists because a compositor can disturb the user's
   session. That risk does not apply here.
4. *Physical evidence* is not part of Task 31. The service closes on the
   owned-instance loopback. Task 32's required physical tone, and Task 48's
   device matrix, cover real devices.

**Taken by the agent within the task's instructions.** The design
decisions D467 to D470 settle the following:
- The thread ownership and the SDL boundary (D467).
- The stream, buffer and clock rules (D468).
- Window-bridge operation 114 and how guest callbacks are reached (D469).
- The owned instance and the loopback analysis (D470).

In short:
- *Real-time callbacks.* SDL's callback threads only touch atomics and an
  eventfd.
- *Guest callbacks.* They run on ordinary guest threads that the API DLLs
  create, as Windows' own audio DLLs do. They are never called from a host
  thread.
- *Measured quantities only.* The clock reports the frames SDL took from a
  stream, not frames a speaker played, and no latency is claimed.

**What this rules out.**
- A direct PipeWire, ALSA or PulseAudio path beside SDL.
- Endpoint identities that SDL cannot report.
- An audio sink or source added to the user's own PipeWire session by a
  test.
- Claiming device latency or played position without a measurement.
- Physical device evidence in Task 31.
