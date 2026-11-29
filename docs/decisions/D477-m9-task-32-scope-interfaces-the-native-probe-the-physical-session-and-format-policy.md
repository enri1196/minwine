# D477. M9 Task 32: scope, interfaces, the native probe, the physical session and the format policy

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D503, D508, D511, D529, D530
- **Superseded by:** —

**Decision.** Task 32 implements mmdevapi and WASAPI's shared mode in a
new guest `mmdevapi.dll` over window-bridge operation 114 (D469, D475).
It provides the shared-mode interface set below and leaves five
interfaces out. Undocumented behaviour is taken from two native runs of
the probe `m9_wasapi_probe`: one on a plain Windows runner, one on a
runner with a pinned virtual audio driver installed by the CI job. A
supervised run on the user's own hardware gives the physical tone
evidence through a loopback cable. ActivateAudioInterfaceAsync is
implemented within stated bounds, and the seven undocumented exports
of the ledger move to `POST`. Formats follow Windows exactly. The user
chose these five answers on 2026-11-27, after the slice 0 orientation and
before any code. There is no standing approval: each commit, push,
native run and download is asked for in the chat.

**Context** (slice 0, `master` at `7dba4b9`; the orientation is in Task
32's execution record):
- *The ledger* gives Task 32 eight `mmdevapi.dll` exports and no COM
  interface: the ledger tracks exports only. One export is documented,
  `ActivateAudioInterfaceAsync`. The other seven are undocumented helpers
  that Windows' own components call. The reference list (mingw-w64's
  import library) lacks `DllGetClassObject` and `DllCanUnloadNow`, which
  `CoCreateInstance(CLSID_MMDeviceEnumerator)` needs.
- *Programs.* The corpus imports no audio API. Of the selected targets,
  Chocolate Doom bundles SDL2, whose Windows audio reaches WASAPI through
  COM.
- *SDL's figures* (Task 31's last `audio-loopback` run): before a stream
  opens them, SDL reports the owned instance's devices as S16 at
  44100 Hz with 1024-frame buffers. They become F32 at 48000 Hz once a
  48000 Hz F32 stream opens them first (D473). SDL's figure is therefore
  not a mix format. The 1024-frame buffer paces the stream events.
- *GitHub's Windows runners have no audio device.* Most WASAPI calls need
  an endpoint, so a plain runner shows only what Windows does without
  one.

**The user's answers (2026-11-27).**

1. *Interfaces.* Task 32 provides the following, in shared mode only:
   - IMMDeviceEnumerator, IMMDeviceCollection, IMMDevice and IMMEndpoint;
   - a read-only IPropertyStore;
   - IMMNotificationClient registration;
   - IAudioClient, IAudioClient2 and IAudioClient3;
   - IAudioRenderClient and IAudioCaptureClient;
   - IAudioClock and IAudioClock2;
   - IAudioStreamVolume and IChannelAudioVolume;
   - ISimpleAudioVolume;
   - IAudioSessionControl and IAudioSessionControl2. IAudioSessionEvents
     is delivered for a lost device (`OnSessionDisconnected`);
   - IAudioSessionManager and IAudioSessionManager2, with
     GetAudioSessionControl and GetSimpleAudioVolume.

   Left out, each answered as Windows answers for an interface or flag
   the device does not provide (the probe's `activate-random` and
   `init-mix-badflag` lines say what that is):
   - *IAudioEndpointVolume.* It is the endpoint's system-wide master
     volume. SDL has no control of it, and minwine does not change the
     user's system volume. A volume kept inside the process would not be
     Windows' meaning of the interface.
   - *IAudioMeterInformation.* It reports the peak of the endpoint's mixed
     output, which SDL does not expose. A peak computed from the
     program's own writes is not that meter.
   - *IDeviceTopology.* It describes the hardware's connectors and jacks,
     which SDL does not report.
   - *IAudioClockAdjustment and `AUDCLNT_STREAMFLAGS_RATEADJUST`.* No
     target or corpus program needs them, and operation 114 has no rate
     control. SDL's frequency ratio could support them later, under an
     entry of their own.
   - *Loopback capture (`AUDCLNT_STREAMFLAGS_LOOPBACK`).* Operation 114 has
     no stream that captures a playback endpoint's mix.

   The session enumerator (IAudioSessionEnumerator,
   IAudioSessionNotification) is not provided either. Exclusive mode stays
   unsupported, as the task's instruction 3 requires.

2. *The native probe.* `tests/guest-progs/m9_wasapi_probe.c` observes
   only. It prints no address, pid, device name or path. It runs twice
   through `.github/workflows/m9-inherit-windows.yml`:
   - *Run 1:* on a plain `windows-2025` runner, with the workflow
     unchanged (`audio` = `none`). It gives mmdevapi's exports and
     ordinals, the class registration, and the enumerator's answers
     without an endpoint.
   - *Run 2:* the same workflow with `audio` = `scream`. The job first
     installs Scream 4.0, a virtual audio driver (MS-PL), then runs every
     device family.

   The Scream rules:
   - Scream is downloaded only inside that CI job, from one exact URL.
   - The job checks the archive against a SHA-256 pinned in the workflow
     and checks each file it uses against the git blob id of the same
     file at the upstream tag `4.0`. A mismatch stops the job before
     anything is installed.
   - Scream is never downloaded or run on a development host, never
     committed, and never used by a build, a test or minwine itself.
   - Its pin is listed in `docs/dependencies.md` §1e. This entry is its
     dependency decision: it is a CI-only test tool and not a minwine
     dependency.

   Scream's driver is cross-signed. Windows may refuse to load it where
   Secure Boot applies. If run 2 cannot install it, the run keeps its
   number and evidence, and the next step goes back to the user. No other
   driver is chosen in advance.

   Each push and each run needs the user's yes. The outputs are filed
   unedited under `docs/m9-evidence/task32-wasapi-probe-r<N>-windows/`.
   The design entries that depend on them (formats, buffer sizes, clock
   units, sequencing answers, exports and ordinals, registration) are
   recorded after the runs and before their code.

3. *The physical session.* The physical tone evidence comes from one
   supervised run on the developer's desktop, with the user present. A
   loopback cable connects the Realtek ALC1220's analog line-out to its
   line-in. The fixture plays its tone to the analog output, `pw-record`
   records the ALC1220's analog capture, and xtask's tone analysis (D476)
   checks the recording.

   The run is the one exception to the rule that audio tests run only in
   the profile's owned PipeWire instance. It joins the user's own PipeWire
   session as a client.

   It may:
   - play the fixture's stream to the output the user has selected;
   - record the analog input with `pw-record`, under a timeout, stopped by
     its exact PID.

   It never:
   - starts, stops, restarts, signals, kills or reconfigures the user's
     `pipewire`, `pipewire-pulse` or `wireplumber` processes;
   - changes a default device, a volume, a card profile or a route;
   - loads a module, or creates or destroys a sink or a source.

   The user selects the output and sets the volume before the run. The
   `audio-loopback` profile itself is unchanged: D466 item 3 and D470
   still hold for every automated run. The evidence goes to
   `docs/m9-evidence/task32-physical/`.

4. *ActivateAudioInterfaceAsync and the undocumented exports.*
   `ActivateAudioInterfaceAsync` is implemented for these device
   interface paths:
   - the default render and capture device interfaces
     (`DEVINTERFACE_AUDIO_RENDER` and `DEVINTERFACE_AUDIO_CAPTURE` as GUID
     text). These give a *following* stream (D468), which is Windows 10's
     automatic stream routing for the default device;
   - an endpoint's device interface path (`\\?\SWD#MMDEVAPI#<endpoint
     id>#{interface class}`), which gives a *fixed* stream.

   It activates IAudioClient, IAudioClient2 and IAudioClient3. The
   completion runs on a worker thread, which is the guest's own (D469).
   Any other path, interface or activation parameter fails as the
   documentation and the probe say.

   The seven undocumented exports are `MMDeviceGetDeviceEnumerator`,
   `MMDeviceCreateRegistryPropertyStore`, `GetClassFromEndpointId`,
   `GetEndpointIdFromDeviceInterfaceId`, `GetEndpointGuidFromEndpointId`,
   `GetSessionIdFromEndpointId` and `GetNeverSetAsDefaultProperty`. They
   stay absent, so `GetProcAddress` returns NULL. They have no
   documentation to follow, and no corpus or target program calls them.
   A scope rule ahead of `mmdevapi-device` in `docs/m9-scope-rules.tsv`
   moves them to `POST`. The same change adds `DllGetClassObject` and
   `DllCanUnloadNow` to Task 32, through `ref` lines in `api/scope.txt`.
   The ledger is then regenerated with `docs/m9-ledger.awk`.

5. *Format policy.* This follows the user's standing rule, "Windows, not
   Wine; do better where possible".
   - Without `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`, `Initialize` and
     `IsFormatSupported` accept exactly the formats Windows accepts in
     shared mode. `IsFormatSupported` gives Windows' closest match, as the
     probe shows them.
   - With `AUTOCONVERTPCM`, with or without
     `AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY`, any format D468 and D474
     accept is opened. SDL does the conversion, and its one resampler
     serves for the default quality.
   - Operation 114 still never names a closest format (D469). The DLL
     builds it.

**Taken by the agent within the task's instructions.** The other design
choices (the DLL's layout, endpoint ID strings and properties, the mix
format, the mapping of each interface onto operation 114, threads and
notifications, the HRESULT mapping and the fixtures) are recorded as
their own entries. Those that depend on the probe are recorded after
its runs. D478 is recorded now, because it does not depend on them.

**What this rules out.**
- An imitation of the endpoint volume, the meter, the topology, rate
  adjustment or loopback capture.
- Guessed behaviour for undocumented exports.
- Accepting formats in shared mode that Windows refuses without
  `AUTOCONVERTPCM`.
- Downloading or running Scream anywhere but inside a CI job, or without
  its pinned hash.
- Any change to the user's PipeWire processes or configuration, and any
  automated test in the user's session.
- Native runs, pushes or downloads without the user's yes.
