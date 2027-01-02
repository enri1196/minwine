# D467. M9 Task 31: the SDL audio service, thread ownership, endpoints and device events

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D472, D1600, D1655
- **Superseded by:** —

**Decision.** SDL's audio subsystem is started on demand on the original
main thread, by a process's first audio request. That thread pumps SDL's
audio events into an endpoint table with generations. Opening, closing,
writing, reading and stopping streams happen on the calling runtime
thread, through a `Send + Sync` handle in `sys`. The handle calls only
SDL functions whose documentation says they are safe from any thread.
SDL's own audio threads run minwine code only in a stream callback. That
callback touches atomics and one eventfd and nothing else. This follows
D466 (scope) and D220/D231/D232 (main thread, private commands, callback
rules).

**Threads and what each one owns.**

| Thread | Owns | Never does |
|---|---|---|
| Original main thread (`sys::sdl::Owner`'s audio part) | `SDL_InitSubSystem(SDL_INIT_AUDIO)` and its quit, event pumping, the endpoint table's input, default-device polling | stream data, guest memory, NT state |
| A runtime thread in a guest's audio call | opening/closing SDL logical devices and streams, put/get/clear/pause/resume, reading counters | waiting on the main thread for data-path work |
| SDL's device threads (playback, capture) | running the stream callback | allocating, locking anything but SDL's own stream lock (already held), guest memory, NT locks, guest code, logging |
| The runtime's relay (D469) | turning eventfd wakes into NT event signals and capture trimming | running guest code |

SDL 3.4.20 documents every audio function used here as safe from any
thread, except `SDL_UnlockAudioStream`, which is not used. Subsystem
initialisation and `SDL_PumpEvents` stay on the main thread (SDL's
documented requirement, D220). Opening a PipeWire stream waits for the
server. Doing it on the calling thread keeps that wait off the main loop,
which also pumps windows and pads. `sys::sdl::Owner` stays non-`Send`, as
D231 requires. The new handle carries no window, video or pad state, so
D231's rule (only `sys` calls SDL) still holds.

**Start.** The first audio operation in a process posts a platform
command, `Audio(Start)`. The main thread then:
- sets `SDL_HINT_AUDIO_DRIVER` to `pipewire`;
- sets `SDL_HINT_AUDIO_DEVICE_STREAM_NAME` to the guest executable's base
  name, so mixers name the stream after the program;
- calls `SDL_InitSubSystem(SDL_INIT_AUDIO)`;
- pumps once, so the endpoints present at start are in the table before
  the first answer.

If PipeWire is absent there is no fallback to another driver. The failure
is logged once as `restriction audio-unavailable`, the endpoint list is
empty and every open fails with "no device". A console program gets audio
without video. While the audio part is on, the main loop pumps at least
every 8 ms, the gamepad part's idle interval (D454). The data path never
waits for a pump.

**Endpoints.** The service lists one endpoint per physical SDL device
(`SDL_IsAudioDevicePhysical`), in each direction. Each record holds:
- its *stable GUID* (D466 item 2): a name-based UUID (version 5, SHA-1,
  RFC 9562) under a fixed minwine namespace GUID, over the direction, the
  UTF-8 name and the occurrence. The occurrence is the device's place, from
  0, among the present devices with the same direction and name, in SDL's
  instance-id order (arrival order). The SHA-1 code is original, in the safe
  `platform` crate, and tested against the published FIPS 180 vectors;
- its name, as SDL reports it;
- its state: *active* while SDL lists it, *absent* once removed. An absent
  endpoint stays in the process's table, so a guest's identity for it keeps
  resolving. Nothing is persisted across processes;
- SDL's device format (`SDL_GetAudioDeviceFormat`: format, channels, rate,
  buffer frames), labelled as **SDL's choice**. The spike saw 44100 Hz
  reported for a 48000 Hz graph, so it is not a measurement of the server or
  the hardware;
- whether it is the current default for its direction.

An SDL instance id is a key into the table only. It never becomes a guest
identity, and a device that comes back (a new instance id) maps to the same
GUID when its name and occurrence match. That is Windows' behaviour for a
replugged device: the same endpoint ID returns.

**Device events.** On each pump the main thread turns SDL's
`AUDIO_DEVICE_ADDED`, `REMOVED` and `FORMAT_CHANGED` events into owned
records. It also reads the name behind `SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK`
and `..._RECORDING`, because SDL raises no event when the default changes
(spike). Each change bumps the table's *generation* and queues one
notification for the process:
- endpoint added;
- endpoint removed;
- default changed (direction, new GUID);
- device format changed.

The queue holds at most 64 notifications. On overflow the oldest are
dropped and a `lost` flag is set, which tells the reader to re-list. A
reader holds a generation, never an SDL id. Windows has three default roles
(console, multimedia, communications). SDL knows one default per direction,
so Task 32 reports that one for every role.

**Device loss.** When SDL removes a device, every stream opened on that
*fixed* endpoint becomes *invalidated* (D468): writes and reads fail, and
its notification event fires. SDL's zombie device keeps consuming, but the
service stops feeding it. A stream that follows the default (D468) is moved
by SDL itself, and the service records a "rerouted" notification.

**Shutdown.** Streams are destroyed, after their callbacks are detached,
when they close, at process exit (`stop_platform`) or at service stop.
The owner quits the audio subsystem in D232's `ObjectsDestroyed` phase.

**Rules out.**
- SDL calls from `platform`, `runtime` or guest crates.
- Any main-thread round trip on the data path.
- A second PipeWire connection or driver fallback.
- SDL instance ids, SDL pointers or PipeWire ids visible to guests.
- Persisting endpoints in the prefix in Task 31 (Task 32 may record them in
  the registry under its own decision).
