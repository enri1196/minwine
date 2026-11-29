# D486. M9 Task 32: the clock, the stream volume, the services' lifetimes and endpoint invalidation (amends D482)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D488, D489, D490, D494, D517, D519, D531
- **Superseded by:** —

**Decision.** `IAudioClient::GetService` gives IAudioRenderClient (D485),
IAudioClock (with IAudioClock2) and IAudioStreamVolume over operation
114, each a new object that holds a reference on its client. The clock
reports the frames SDL took, in bytes, with STATUS's query time; the
stream volume is operation 114's per-channel factors. A stream that
operation 114 reports invalidated makes every call that needs the
stream answer `AUDCLNT_E_DEVICE_INVALIDATED`. Some operation 114
statuses map differently where a page names the condition (amends D482).
This follows Microsoft Learn's pages "IAudioClient::GetService",
"IAudioClock::GetFrequency", "::GetPosition", "::GetCharacteristics",
"IAudioClock2::GetDevicePosition", "IAudioStreamVolume" and its methods'
pages, read on 2026-11-28. What they leave open is marked **to check**
with the `m9_wasapi_probe` line that settles it.

**1. GetService(riid, ppv).** NULL `ppv` is `E_POINTER`; otherwise
`*ppv` is NULL on every failure ("If the GetService call fails, *ppv is
NULL"). Then, in order: `AUDCLNT_E_NOT_INITIALIZED`;
`AUDCLNT_E_DEVICE_INVALIDATED`; the interface:
- `IAudioRenderClient` on a render client, `IAudioClock`,
  `IAudioStreamVolume`: a new object, `S_OK`. **To check (r2
  `render-getservice-twice`):** whether Windows gives the same object
  twice.
- `IAudioRenderClient` on a capture client, `IAudioCaptureClient` on a
  render client: `AUDCLNT_E_WRONG_ENDPOINT_TYPE`, as documented
  (loopback is not provided, D477).
- `IAudioCaptureClient` on a capture client, `ISimpleAudioVolume`,
  `IChannelAudioVolume`, `IAudioSessionControl`: `E_NOINTERFACE` until
  slice 5. This is **temporary**: they are in D477's set. The first such
  request is logged once per process as `restriction
  wasapi-audio-service absent (slice): IAudioClient::GetService(<name>)
  asked; answers E_NOINTERFACE until Task 32 slice 5 (D486)`.
- `IAudioClockAdjustment` (left out, D477), `IAudioClock2` (reached by
  `QueryInterface` on the clock, not listed among GetService's services),
  `IAudioClientDuckingControl`, `IMFTrustedOutput` and anything else:
  `E_NOINTERFACE` ("The requested interface is not available"). **To
  check (r2 `render-getservice-clock2`, `-clockadj`, `-random`).**

**2. Lifetimes.** Each service object holds one reference on its client
and releases it when its own count reaches 0. So the client, its
stream and its buffer outlive the program's last IAudioClient reference
while a service is alive, and the stream closes (CLOSE) only when the
last of them goes. GetService's page asks the program to release every
service as well as the client ("To release the IAudioClient object and
free all its associated resources, the client must release all
references to any service objects"); this is that rule. Services answer
`QueryInterface` for IUnknown and their own interface (the clock also
IAudioClock2); they aggregate no marshaler. **To check (r2
`*-qi-*`):** IMarshal and IAgileObject on the services. The page's
threading rule ("release a service from the same thread that releases
the IAudioClient object") is the program's, not enforced.

**3. IAudioClock and IAudioClock2.**
- *Units.* The position is in bytes and the frequency in bytes per
  second: `nAvgBytesPerSec` of the stream's format. The page leaves the
  unit undefined and gives this pair as its example ("if [...] GetPosition
  expresses the position p as a byte offset, the GetFrequency method
  expresses the frequency f in bytes per second"); p/f is seconds either
  way. The frequency never changes for the stream. **To check (r2
  `clock-freq`, `clock-position-unit`).**
- *GetPosition(p, qpc).* `p` is STATUS's `consumed` (the frames SDL took,
  D468) times `nBlockAlign`. It is not the sample "currently playing
  through the speakers": D468 rules out presenting a played position, so
  minwine reports what it measures, which runs ahead of the speaker by
  SDL's buffer and PipeWire's latency. It is 0 after `Initialize` and
  after `Reset`, frozen while stopped, and never decreases between
  Resets: the client keeps the last value of the epoch and never answers
  less ("Successive device readings are monotonically increasing"). `qpc`
  (may be NULL) is STATUS's query time, the moment `consumed` was read,
  in the performance counter's units, which are already 100 ns (10 MHz,
  D53, D475 item 9). NULL `p` is `E_POINTER`. `S_FALSE` is never
  answered (it is for exclusive mode).
- *D471's open point.* The clock uses the query time, never the
  callback time, so the one-count step back D471 saw in the callback time
  cannot reach it. No clamp of times is needed. **To check (r2
  `clock-qpc-relation`, `clock-position-*`).**
- *GetCharacteristics* is "reserved for future use": it writes 0 and
  answers `S_OK`; NULL is `E_POINTER`. **To check (r2
  `clock-characteristics`).**
- *IAudioClock2::GetDevicePosition(p, qpc)* gives the position "in
  frames [...] directly from the hardware" at the device's rate.
  minwine's nearest figure is `consumed` converted to SDL's device rate
  from STATUS (rounded down; the stream's rate when SDL reports none),
  with the same query time. Before the first `Start` since `Initialize` or
  `Reset` it answers `AUDCLNT_S_POSITION_STALLED` (documented: "Start
  method has not been called for this stream") with that value. **To
  check (r2 `clock2-device-position*`).**
- An invalidated stream: `AUDCLNT_E_DEVICE_INVALIDATED` from all three.

**4. IAudioStreamVolume.** One level per channel of the stream's format,
1.0 at `Initialize`, kept in the client (so every volume object of one
client agrees).
- `GetChannelCount` gives the format's channels. `SetChannelVolume(i,
  level)` and `GetChannelVolume(i, out)`: an index at or past the count,
  or a level outside 0.0 to 1.0 (NaN included), is `E_INVALIDARG`, as the
  page says. `SetAllVolumes(n, levels)` and `GetAllVolumes(n, out)`: `n`
  other than the channel count, or a level out of range, is
  `E_INVALIDARG`; NULL arrays are `E_POINTER`. A refused `SetAllVolumes`
  changes no level. **To check (r2 `streamvol-*`):** the Get methods'
  codes, which the Set pages' are assumed to match.
- Each change sends GAIN with the levels as per-channel factors (D468:
  "per-channel factors (for Task 32's channel volumes)"), applied by the
  runtime's copy of each WRITE, so they affect frames released after the
  change. All levels at 1.0 send no factors. SDL's scalar gain stays 1.0:
  it is the session volumes' (slice 5). The page's "effective volume" is
  the product of the stream, channel, session and policy levels; slice 5
  adds the session factors to the same product.
- An invalidated stream: `AUDCLNT_E_DEVICE_INVALIDATED`.

**5. Statuses at their call sites (amends D482).** D482 maps a status
alone. These calls map some statuses differently, because their pages
name the condition:
- `Initialize`'s OPEN: `STATUS_NO_SUCH_DEVICE` (the endpoint went between
  `Activate` and `Initialize`) is `AUDCLNT_E_DEVICE_INVALIDATED` ("The
  audio endpoint device has been unplugged [...] or otherwise made
  unavailable"), as D482 foresaw. `STATUS_INVALID_BUFFER_SIZE` (a size
  above two seconds) is `AUDCLNT_E_BUFFER_SIZE_ERROR`, the page's code for
  a "buffer duration value [...] out of range", there documented for
  exclusive mode: **to check** (r2 `init-mix-20000001` and above).
- `SetEventHandle`'s EVENT: `STATUS_INVALID_HANDLE`,
  `STATUS_OBJECT_TYPE_MISMATCH` and `STATUS_ACCESS_DENIED` (D478) are
  `E_INVALIDARG` ("an invalid handle").
- `IsFormatSupported`'s FORMAT: `STATUS_NO_SUCH_DEVICE` is
  `AUDCLNT_E_DEVICE_INVALIDATED`, `STATUS_NOT_SUPPORTED`
  `AUDCLNT_E_UNSUPPORTED_FORMAT`.
- Everything else keeps D482's table; the pending statuses still answer
  `E_FAIL` with their one log line.

**6. Invalidation.** A stream is invalidated when its fixed endpoint goes
(D467, D474 item 5).
- The client learns it from any operation 114 answer
  `STATUS_DEVICE_REMOVED` or a STATUS whose state is invalidated. From
  then on `GetCurrentPadding`, `GetBufferSize`, `GetStreamLatency`,
  `Start`, `Reset`, `GetService`, `GetBuffer`, `ReleaseBuffer`, the clock
  and the stream volume answer `AUDCLNT_E_DEVICE_INVALIDATED`, the code
  each page lists for an unplugged device. `Stop` succeeds (D483 item 3),
  `SetEventHandle` still sets the event (D485), and `Release` closes the
  stream.
- The relay sets the stream's event once when it finds the stream
  invalidated (D475 item 7), so an event-driven client wakes and sees the
  code.
- The program recovers as Windows programs do: it releases the client,
  takes the default endpoint again (`GetDefaultAudioEndpoint`, which now
  names the new default, D480) and activates a new client there. A
  following stream that moves by itself is ActivateAudioInterfaceAsync's
  (D483 item 1).
- **Not tested in slice 4:** the `audio-loopback` profile cannot remove a
  device until slice 5's hotplug key; the host crate's tests cover the
  client's side.

**Rules out.**
- A position presented as played, or a clock that steps back within an
  epoch.
- A service that can outlive its client's stream.
- A volume kept in the DLL that the samples do not show.
- Silent success for a service in D477's set that is not built yet.
