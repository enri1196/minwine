# D500. M9 Task 33: waveOut is a client of mmdevapi and WASAPI; Task 32 is a hard dependency

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D504, D513, D514
- **Superseded by:** —

**Decision.** minwine's waveOut sits on mmdevapi and WASAPI shared mode
inside the guest, as Windows' waveOut has since Windows Vista. winmm is a
COM client of minwine's own `mmdevapi.dll` (Task 32): it enumerates
endpoints with IMMDeviceEnumerator and plays through IAudioClient in
shared mode with `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`, IAudioRenderClient
and an event-driven buffer. It does not call window-bridge operation 114
itself. The user chose this on 2026-11-28 (question Q2 of the slice 0
orientation), over the orientation's recommendation of operation 114
directly. Task 32 is therefore a hard dependency of Task 33's waveOut and
PlaySound slices, which start only once Task 32 is [DONE].

**Context.** On Windows since Vista, the legacy APIs are clients of the
audio engine through the same shared-mode path WASAPI uses: formats are
converted to the engine's mix format, `WAVE_MAPPER` is the default
endpoint, and since Windows 7 a stream opened on the default device follows
it when the default changes (Microsoft Learn, "Stream Routing
Implementation for Legacy Audio APIs"; relied on, not re-read in this
session). Layering winmm on mmdevapi gives one session and one
endpoint-to-ID mapping with WASAPI, so a volume set through waveOut is the
session volume WASAPI programs see. The orientation's alternative (winmm
over operation 114, a per-process volume inside winmm) is not taken.

**1. Threads and COM.** winmm never initializes COM on a program's
thread: a program may call waveOut from an STA, from the MTA or with no
apartment, and its apartment must not change. Every COM call runs on a
winmm worker thread initialized with `COINIT_MULTITHREADED`. mmdevapi's
objects are agile (D320, D479), so a client made there may be used from
that thread for the stream's life. The worker waits on the client's event
(D485) and on its own command event, fills buffers from the queued headers
and runs `CALLBACK_FUNCTION` callbacks (D469: guest DLLs create their own
callback threads). Whether Windows runs function callbacks on the thread
that services the buffers, one per stream or one per process, is **to
check** (the probe's `cb-function-*` lines).

**2. `WAVE_MAPPER` follows the default.** A stream opened on `WAVE_MAPPER`
(and a numbered device opened with `WAVE_MAPPED`) is a *following* client
(D494): winmm activates it through `ActivateAudioInterfaceAsync` with the
GUID text of `DEVINTERFACE_AUDIO_RENDER`, the one documented route to a
client of "the default audio render device" that follows it (D493, D494).
`waveOutOpen` waits for the completion on its own event; the completion
runs on mmdevapi's worker thread (D493). Which internal route Windows'
winmm takes is not documented and not visible to a program; what is
visible (the stream moves with the default) is **to check** in the shared
physical session (D503). `WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE` names
the default communications device: minwine has one default for every role
(D480 item 3), so it gives the same following client.

**3. Numbered devices.** Device IDs 0 to `waveOutGetNumDevs() - 1` are the
active render endpoints in the order `IMMDeviceEnumerator::
EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)` gives them, each opened
as a *fixed* client through `IMMDevice::Activate` (D483 item 1, D497). The
order and whether device 0 is the default endpoint are **to check** (the
probe's `dev-*-endpoint-index` lines map each device's function instance
ID onto the enumeration). The device list is taken when the first winmm
call needs it and refreshed when mmdevapi reports a device change
(IMMNotificationClient, D481); a handle keeps its endpoint for its life.

**4. Position and `WOM_DONE`.** Position comes from the client's clock
and padding: the bytes played are the frames written less the padding
(D485), counted from the open or the last `waveOutReset`, never past what
was written. A header is done, and its `WHDR_DONE` and callback are
delivered, when the played position passes its last byte (after its last
loop). A timer tick alone never completes a header (Task 32's instruction
3). `TIME_*` formats Windows does not convert are answered with the
`wType` Windows substitutes (**to check**, the probe's `pos-*` lines).

**5. Volume.** `waveOutSetVolume`'s two words (left low, right high; a
mono device uses the low word) set the volumes of the stream's session
through IChannelAudioVolume (channels 0 and 1), as a linear factor
`word / 0xFFFF`. That the session (not the stream, not the endpoint) is
what Windows changes, the scale, and what `waveOutGetVolume` reads after a
change made through ISimpleAudioVolume are **to check** (the probe's
`vol-*` lines). The endpoint volume (IAudioEndpointVolume) is never
changed (D477 item 1).

**6. Device loss.** A fixed client whose endpoint goes answers
`AUDCLNT_E_DEVICE_INVALIDATED` (D486 item 6). winmm then returns every
queued header done, as `waveOutReset` would, and later calls on the handle
answer `MMSYSERR_NODRIVER`; **to check** (no native observation is planned
for device removal; the error is the one Microsoft documents for "no device
driver present"). A following client is never invalidated (D494).

**7. Where the code goes.** Host-testable logic in a new no_std,
`forbid(unsafe_code)` crate `crates/winmm` (the WAVEHDR state machine and
queue, loops, MMTIME conversion and DWORD wrap, callback-flag parsing, the
format policy over `wasapi::format`, the timer queue on 64-bit deadlines,
the period counts, the error texts and the MIDI answers). The guest DLL is
`guest-dlls/winmm`, at the next free base `0x3FF8_1A00_0000`, listed in
`docs/abi.md` when it is added (slice 2). It imports ntdll and kernelbase
statically. combase, mmdevapi and user32 are loaded when a call first
needs them (the first device call for COM, the first `CALLBACK_WINDOW` or
`CALLBACK_THREAD` open for user32), so that a program that uses only the
time functions, as SDL3 does, loads no COM. The probe's `loaded-*` lines
record what Windows' winmm loads; **to check**.

**8. The dependency.** The plan lists Tasks 08, 23 and 31 as Task 33's
dependencies. This entry adds Task 32 as a hard dependency of the waveOut
and PlaySound slices: by §3 rule 1 of `docs/m9-implementation-tasks.md`
they start only once Task 32 is [DONE]. The slices that do not need it
proceed now: the timers and `timeGetTime` (D502), `mmsystemGetVersion`, the
MIDI answers (D499 item 3), the probe (D503) and the host-testable logic of
`crates/winmm`. The task's own text is not rewritten; Task 33's execution
record states the dependency.

**Rules out.**
- winmm calling operation 114 directly, or a winmm volume that WASAPI's
  session interfaces cannot see.
- `CoInitializeEx` on a program's thread.
- Completing a header from a timer rather than from the played position.
- Changing the endpoint (system) volume.
