# D517. M9 Task 32: what native run r4 settled for the audio client, its services and sessions (amends D483 to D489, D492, D496)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D519, D527, D939
- **Superseded by:** —

**Decision.** The client-half "to check" points of D483 to D489 that native
run r4 settles are settled as below, as D516 does for the device half:
where Windows agrees the point is closed; where it differs minwine now
answers as Windows does; where the figure is the device's own (VB-CABLE's
period, latency or buffer minimum against minwine's SDL-backed endpoints),
minwine keeps deriving it the way Windows derives it, from its own device,
and says so. Task 32's slice 9, taken by the agent within the task's
instructions and D477 item 2. The evidence is D516's (run r4, 46186161982,
the probe's lines on the render default "Speakers (VB-Audio Virtual Cable)"
and the capture default "CABLE Output", and the fixtures' `differs` lines).
Microsoft Learn's "IAudioClient::Initialize" (updated 2025-09-05),
"IAudioCaptureClient::GetBuffer" (2025-09-05) and
"IAudioClock::GetCharacteristics" (2024-02-22) were re-read on 2026-11-28.

**1. Settled: Windows agrees.**
- *The mix format (D484 item 1).* 32-bit float `WAVEFORMATEXTENSIBLE`,
  `cbSize` 22, 48000 Hz, 2 channels, mask 0x3, 32 valid bits, on both
  endpoints (`mix`, `capture-mix`): minwine's rule gives the same for a
  stereo endpoint. `GetMixFormat(NULL)` `E_POINTER`.
- *Before Initialize (D483 item 3).* `AUDCLNT_E_NOT_INITIALIZED` from
  GetBufferSize (its out value untouched), GetCurrentPadding,
  GetStreamLatency, Start, Stop, Reset, SetEventHandle and GetService (NULL
  written); GetDevicePeriod with one NULL pointer `S_OK`, both NULL
  `E_POINTER`; IsOffloadCapable `FALSE`.
- *QueryInterface on the client (D483 item 2).* IAudioClient2 and 3 the
  same pointer, IMarshal another, IAudioClock `E_NOINTERFACE`.
- *IsFormatSupported (D484 item 4).* `S_OK` with NULL for the mix rate and
  channels in 16-bit, packed 24-bit, 24-in-32, 32-bit PCM and 32-bit float,
  plain or extensible; a NULL closest-match pointer `E_POINTER`; a NULL
  format `E_POINTER` with NULL written; no channel and ADPCM
  `AUDCLNT_E_UNSUPPORTED_FORMAT` with NULL; exclusive mode
  `AUDCLNT_E_UNSUPPORTED_FORMAT` for every format but the device's own.
- *Initialize (D483 items 4, 5; D484 item 5).* `AUDCLNT_E_ALREADY_INITIALIZED`
  the second time; `hnsPeriodicity` ignored in shared mode
  (`init-mix-periodicity`); event mode with non-zero durations accepted and
  sized as without (`init-mix-event-*`); above the minimum the duration is
  the size (`init-mix-300000 frames=1440`, `-1000000 frames=4800`); without
  `AUTOCONVERTPCM` only the mix rate and channels, any other rate or channel
  count `AUDCLNT_E_UNSUPPORTED_FORMAT`; with it every rate, channel count and
  representation asked (mono, 6 and 8 channels, 8-bit at 22050, 96000 and
  8000 Hz), with or without `SRC_DEFAULT_QUALITY`. The latency is fixed per
  client.
- *The render client (D485).* Start without an event
  `AUDCLNT_E_EVENTHANDLE_NOT_SET`; `SetEventHandle(NULL)` `E_INVALIDARG`;
  GetBuffer past the free space `AUDCLNT_E_BUFFER_TOO_LARGE` with NULL;
  `ReleaseBuffer(0)` after `GetBuffer(0)` `S_OK`; a release without a
  GetBuffer `AUDCLNT_E_OUT_OF_ORDER`; GetBuffer twice
  `AUDCLNT_E_OUT_OF_ORDER` with NULL; a release of more
  `AUDCLNT_E_INVALID_SIZE` and a bad flag `E_INVALIDARG`, each leaving the
  packet checked out (the partial silent release that follows succeeds,
  padding 8); `GetBuffer(n, NULL)` `E_POINTER`; Reset while stopped `S_OK`
  (padding 0), while running `AUDCLNT_E_NOT_STOPPED`; Start twice
  `AUDCLNT_E_NOT_STOPPED`; Stop `S_OK`, again `S_FALSE`.
- *The event (D485 item 4).* One wake per engine period: 102 wakes in a
  second, 9.8 ms apart on average, 11.1 ms at most, with a period of 10 ms,
  no timeout, never a wake with the buffer full (`render-events*`). minwine
  sets the event once per SDL device buffer, which is its engine period
  (D483 item 5): the same rule.
- *GetService (D486 item 1, D488 item 1, D489 item 9).* IAudioRenderClient,
  IAudioClock, IAudioStreamVolume, ISimpleAudioVolume, IChannelAudioVolume
  and IAudioSessionControl `S_OK`; IAudioCaptureClient on a render client
  and IAudioRenderClient on a capture client
  `AUDCLNT_E_WRONG_ENDPOINT_TYPE` with NULL; IAudioClock2 and
  IAudioSessionControl2 `E_NOINTERFACE` (reached by QueryInterface); an
  unknown IID `E_NOINTERFACE`; a NULL out `E_POINTER`.
- *The clock (D486 item 3).* Bytes per second (`clock-freq 384000
  bytes-per-second`); 0 after Initialize with the query time set; a NULL
  QPC pointer `S_OK`, a NULL position `E_POINTER`; the query time within
  the call; never decreasing; frozen while stopped; 0 after Reset.
- *Capture (D488).* `GetNextPacketSize` 0 before Start; one engine period
  per packet (`capture-packet-min-max 480 480`, the 10 ms period); a
  partial release `AUDCLNT_E_INVALID_SIZE`; GetBuffer while one is out
  `AUDCLNT_E_OUT_OF_ORDER` with NULL; no `SILENT` flag (`capture-silent 0`).
- *Volumes and sessions (D486 item 4, D489).* IAudioStreamVolume: 2
  channels, an index past them, 1.1 and a wrong count `E_INVALIDARG`, 0.5
  read back; ISimpleAudioVolume: 1.0 and unmuted, 1.5 and -0.5
  `E_INVALIDARG`; IAudioSessionControl2 the same object; Register and
  Unregister with NULL `E_POINTER`; a client's session inactive while
  stopped, active while running.

**2. Changed: Windows differs.**
- *IsFormatSupported (amends D484 items 2 to 4).* The closest match is the
  mix format itself, whatever was asked (every `fs-shared-closest-*`). The
  speaker mask is not compared: 0, FL alone and FL FR FC on a stereo
  format are all `S_OK` (`fs-shared-f32-48k-2-mask0`, `-maskfl`, `-mask7`);
  a mask naming fewer speakers than channels is no longer malformed (it
  opens in SDL's order). 64-bit float at the mix rate and channels is
  `S_OK` (`fs-shared-f64-48k-2 0x0 null`) though Initialize refuses it.
  `nBlockAlign` is not read (`fs-bad-align 0x0 null`); a wrong
  `nAvgBytesPerSec` is similar, `S_FALSE` with the mix format
  (`fs-bad-bps 0x1 set`); `WAVE_FORMAT_EXTENSIBLE` with `cbSize` 0 is
  `E_INVALIDARG` with NULL (`fs-ext-cb0`); an unknown share mode is
  `AUDCLNT_E_UNSUPPORTED_FORMAT`, with or without a closest-match pointer
  (`fs-bad-mode`, `m9_wasapi`'s `a bad mode got 0x88890008`).
- *Initialize (amends D483 item 4 and D484 item 5).* Exclusive mode is
  `AUDCLNT_E_UNSUPPORTED_FORMAT` for the mix format (`m9_wasapi`'s
  `exclusive mode got 0x88890008`); minwine answers it for every exclusive
  request, as its IsFormatSupported does. A bit no stream flag names is
  `AUDCLNT_E_INVALID_STREAM_FLAG` (`init-mix-badflag 0x88890021`).
  `SRC_DEFAULT_QUALITY` without `AUTOCONVERTPCM` is `E_INVALIDARG` for every
  format (`init-src-only-*`), checked before the format. A negative duration
  is `E_INVALIDARG` (`init-mix-negative`). 64-bit float is
  `AUDCLNT_E_UNSUPPORTED_FORMAT` with and without `AUTOCONVERTPCM`. A format
  at the mix rate and channels opens in the mix format's speaker order,
  whatever its mask (`init-plain-f32-48k-2-mask*` `S_OK`).
- *Durations are not rounded up (amends D483 item 5).* 20000001 at 48000 Hz
  gave 96000 frames (`init-mix-20000001`), although the page says the size
  is rounded up to whole frames: minwine rounds down.
- *A second SetEventHandle is `E_UNEXPECTED` (amends D485 item 4 and D478's
  replacement).* `render-seteventhandle-again 0x8000ffff`, with the same
  handle. The first call's rules stand; NULL is still `E_INVALIDARG` first.
- *`GetBuffer(0)` writes NULL (amends D485 item 2)* (`render-getbuffer-zero
  0x0 null`), although the page says it does not write.
- *GetService (amends D486 items 1, 2).* The render client is the same
  object while it lives (`render-getservice-twice same`): minwine keeps the
  live render or capture client per client (the capture one by the same
  rule, to check) and makes a new one after the last release.
  IAudioClockAdjustment is `E_INVALIDARG` with NULL (`render-getservice-
  clockadj`): a client without `RATEADJUST`, which every minwine client is.
- *IAgileObject on the client (amends D483 item 2).* `S_OK`, another
  pointer (`client-qi-agile 0x0 set other`): minwine answers with the
  aggregated marshaler's IMarshal pointer, whose IUnknown methods are the
  client's.
- *The clock (amends D486 item 3).* `GetCharacteristics` writes 1,
  `AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ` (`clock-characteristics 1`).
  `IAudioClock2::GetDevicePosition` answers `S_OK` before Start
  (`m9_wasapi`'s `GetDevicePosition before Start got 0x0`) and keeps
  counting across Reset: 19046 frames after a Stop and a Reset that took
  GetPosition back to 0 (`clock2-device-position`). minwine adds each
  epoch's frames at SDL's device rate to a base kept at Reset;
  `AUDCLNT_S_POSITION_STALLED` is never answered.
- *An empty capture GetBuffer (amends D488 item 4).*
  `AUDCLNT_S_BUFFER_EMPTY` writes NULL to the data pointer and 0 frames,
  and leaves the flags untouched (`capture-getbuffer-empty 0x8890001
  null`, `-frames-flags 0 77`), against the page's "does not write to"
  `ppData`.
- *`ReleaseBuffer(0)` on a capture client with nothing checked out is `S_OK`
  at any time (amends D488 item 5)* (`capture-release-without-get 0x0` after
  a whole packet was released; `m9_wasapi_capture`'s second
  `ReleaseBuffer(0)`). Another count stays `AUDCLNT_E_OUT_OF_ORDER`.
- *Session state (amends D489 item 2).* A session that never had a stream
  is inactive: the probe's default session opened by the manager
  (`sess-control-state 0`) and `m9_wasapi_session`'s session of a new GUID
  (`an empty session is expired got 0x0`). minwine's session is expired
  only once its last stream went (that answer is to check).
- *NULL value pointers to the session objects (amends D489 items 3, 4, 6).*
  `HRESULT_FROM_WIN32(RPC_X_NULL_REF_POINTER)` (0x800706F4) from
  `GetMasterVolume(NULL)`, `SetAllVolumes(n, NULL)`, `SetDisplayName(NULL)`
  and `GetState(NULL)` (`m9_wasapi_session`): Windows' session objects call
  into the audio service. minwine answers it for every value pointer of
  IAudioSessionControl, ISimpleAudioVolume and IChannelAudioVolume, the
  others by inference (to check); Register, Unregister,
  IAudioSessionControl2 and the manager keep `E_POINTER`.
- *The grouping parameter (amends D489 item 6).* Not GUID_NULL before it is
  set (`m9_wasapi_session`'s `GUID_NULL got 0x0`). minwine gives every new
  session one GUID made per process with `CoCreateGuid` (whether Windows
  gives one per process or per session is to check).

**3. The device's own figures, derived as Windows derives them.**
- *The period.* VB-CABLE: 10 ms default, 2 ms minimum (3 ms for capture);
  IAudioClient3: 480 frames default and maximum, 128 minimum, fundamental 1.
  Windows' default period is its engine's period, the cadence of its
  events (item 1). minwine's engine period is SDL's device buffer (D483
  item 5), so it keeps reporting that, with the minimum and the IAudioClient3
  figures equal to it (no low-latency mode): a 10 ms answer with a 21 ms
  wake would mislead a program that sizes its refill on it. Changing SDL's
  device buffer is operation 114's (Task 31), not this entry's.
- *The latency.* 0 on VB-CABLE for every client (`init-* latency=0`), the
  device's reported latency; minwine's is its SDL buffer (D483 item 5).
- *The buffer minimum.* 1056 frames (22 ms) at the mix format, scaled with
  some resampler margin for other rates (984 at 44100, 1036 with
  `SRC_DEFAULT_QUALITY`); minwine's minimum stays two engine periods (D483
  item 5), the same shape.
- *The clock's position* is the device's (`clock-position-unit
  bytes-below-taken`: behind the frames taken from the buffer); minwine's
  is what SDL took, never an estimate (D468, D486 item 3).
- *The first capture discontinuity.* One of 50 packets carried
  `DATA_DISCONTINUITY` (`capture-discontinuities 1`), which packet not
  said; minwine flags only data it lost (D488).

**4. Kept differences.**
- *Above two seconds.* Windows accepted 3 s and 10 s (`init-mix-30000000
  frames=144000`, `-100000000 frames=480000`). Operation 114's OPEN refuses
  a capacity above two seconds (D474 item 1), so minwine still answers
  `AUDCLNT_E_BUFFER_SIZE_ERROR` there (D486 item 5). Raising that bound is a
  Task 31 change: proposed, not recorded.
- *The loopback flag* is accepted on Windows' render endpoint
  (`init-mix-loopback 0x0`); D477 item 1 leaves loopback capture out, so
  minwine keeps `E_INVALIDARG` with its restriction line. The device's
  exclusive formats (`fs-exclusive-s16-48k-2-ext 0x0`, `-s24-48k-2-ext`)
  stay unsupported (D483). The session enumerator stays out (D489 item 8;
  Windows gives one).

**5. The fixtures (amends D487, D492 and D496 item 2).** `m9_wasapi`
checks items 2's IsFormatSupported mode, exclusive mode, the unknown flag,
`SRC_DEFAULT_QUALITY` alone, the negative duration, the second
SetEventHandle, `GetBuffer(0)`'s NULL, the same render client,
IAudioClockAdjustment, IAgileObject, `GetCharacteristics` and
GetDevicePosition before Start; natively it observes the loopback flag's
answer and goes on with a fresh client (r4's checks after it all came from
the loopback client Windows made), and observes the latency instead of
wanting it positive. `m9_wasapi_capture` checks the empty GetBuffer and
`ReleaseBuffer(0)`. `m9_wasapi_session` checks the NULL codes, the
inactive session and the grouping parameter, and natively observes the
session enumerator, the event counts and the NULL context. The probe adds
the `endpoints` family (every active endpoint's flow, mix format, periods,
engine periods and device format: VB-CABLE's "16 Ch" endpoint among them),
`render-reset-fresh`, GetService twice for the clock and the capture client,
`capture-discontinuity-first`, and the `sessions2` family (the grouping
parameter of two sessions, the state after a session's last stream, the
other NULL answers, the events one registration gets per call).

**Still to check.** Reset on a fresh stream (`S_FALSE`, D483: r4's only
answer came from a loopback client); the mix format of an endpoint whose
channel count is not 1, 2, 4, 6 or 8 (VB-CABLE's "16 Ch": minwine gives 2);
the session events per call and the context of a NULL one (r4's fixture
counted three events per SetMasterVolume, the unchanged level included,
ambiguously); expired after the last stream; the other NULL answers; one
grouping parameter per process or per session; GetBufferSizeLimits and
SetClientProperties (no line); a capture volume and the capture time
relation; which capture packet carries the first discontinuity.

**Rules out.**
- A closest match other than the mix format, or a mask that makes a format
  at the mix rate and channels unsupported.
- `AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED`, `E_INVALIDARG` for an unknown
  stream flag, or a duration rounded up.
- A second SetEventHandle that replaces the first.
- `AUDCLNT_S_POSITION_STALLED`, or a device position that Reset takes back.
- An expired session that never had a stream, or a GUID_NULL grouping
  parameter by default.
- Reporting another device's period, latency or buffer minimum as
  minwine's.
