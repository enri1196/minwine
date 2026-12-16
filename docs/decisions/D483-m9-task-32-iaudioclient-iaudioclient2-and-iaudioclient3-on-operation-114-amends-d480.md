# D483. M9 Task 32: IAudioClient, IAudioClient2 and IAudioClient3 on operation 114 (amends D480)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D488, D489, D493, D494, D517, D519, D526, D531, D939
- **Superseded by:** —

**Decision.** `IMMDevice::Activate` gives one audio client object for
IAudioClient, IAudioClient2 and IAudioClient3. The client opens one
operation 114 playback or capture stream (D468, D469, D475) on its
endpoint at `Initialize` and closes it when its last reference goes. Its
methods answer as Microsoft Learn's reference pages for them document,
read on 2026-11-28: "IAudioClient::Initialize", "::GetBufferSize",
"::GetStreamLatency", "::GetCurrentPadding", "::GetDevicePeriod",
"::Start", "::Stop", "::Reset", "::SetEventHandle", "::GetService",
"IAudioClient2::IsOffloadCapable", "::SetClientProperties",
"::GetBufferSizeLimits", "IAudioClient3::GetSharedModeEnginePeriod",
"::GetCurrentSharedModeEnginePeriod", "::InitializeSharedAudioStream" and
"AUDCLNT_STREAMFLAGS_XXX Constants". Where the pages leave a point open,
minwine's choice is stated and marked **to check** with the line of the
native probe `m9_wasapi_probe` that settles it (D477 item 2: run r1 on a
plain runner, r2 with Scream). The probe has not run yet. The formats are
D484's; the render client and event-driven mode D485's; the clock, the
stream volume, the services and invalidation D486's. This is slice 4 of
Task 32, taken by the agent within the task's instructions and D477's
"taken by the agent" paragraph.

**1. Activation (amends D480 item 6).** `Activate` with IID_IAudioClient,
IID_IAudioClient2 or IID_IAudioClient3 on an active endpoint makes a new
client and answers `S_OK`; D480's temporary `E_NOINTERFACE` and its
restriction line for these three end. The session managers keep D480's
temporary answer until slice 5, logged once as before. The client is
bound to its endpoint: it opens a *fixed* stream on the endpoint's GUID
(D468). A *following* stream, which moves with the default, is
ActivateAudioInterfaceAsync's (D477 item 4, a later slice).

**2. The object.** One heap object with one vtable, IAudioClient3's,
which begins with IAudioClient2's and IAudioClient's slots, and one
reference count. `QueryInterface` answers IUnknown, IAudioClient,
IAudioClient2 and IAudioClient3 with the same pointer, and IMarshal
through an aggregated free-threaded marshaler, as D479 does for the
devices (D320: MMDevice objects are called in their caller's apartment).
Every other IID is `E_NOINTERFACE` with NULL. **To check (r2
`client-qi-*`):** IAgileObject, IMarshal and IAudioClock on the client.
Every method that reads or changes the stream or the client's state
takes the client's SRW lock, so calls from several threads are serialised
and a Reset is never seen half done; the endpoint queries (GetMixFormat,
IsFormatSupported, GetDevicePeriod) read only the endpoint table.

**3. States.** Uninitialised; then, after a successful `Initialize`,
stopped or running. A failed `Initialize` leaves the client
uninitialised, so it may be called again: the page allows either
("might fail and return error code E_ALREADY_INITIALIZED").
- Before `Initialize`, `GetBufferSize`, `GetCurrentPadding`,
  `GetStreamLatency`, `Start`, `Stop`, `Reset`, `SetEventHandle` and
  `GetService` answer `AUDCLNT_E_NOT_INITIALIZED` (each page: "All calls
  to this method will fail with the error AUDCLNT_E_NOT_INITIALIZED until
  the client initializes the audio stream"). A NULL out-pointer is
  `E_POINTER` before that, as for every method here.
- `GetMixFormat`, `IsFormatSupported`, `GetDevicePeriod`,
  `IsOffloadCapable`, `GetBufferSizeLimits` and the two IAudioClient3
  queries work before `Initialize` ("These methods can be called any time
  after activating"; GetBufferSizeLimits: "does not require prior audio
  stream initialization").
- `Start` (START_STREAM): `AUDCLNT_E_EVENTHANDLE_NOT_SET` for an
  event-driven client without an event, `AUDCLNT_E_NOT_STOPPED` when
  running, `AUDCLNT_E_DEVICE_INVALIDATED` once invalidated (D486), else
  `S_OK`. Operation 114's "already running" answer is never reached.
- `Stop` (STOP_STREAM): `S_OK` when it stopped the stream, `S_FALSE` when
  it was already stopped. An invalidated stream plays nothing, so `Stop`
  on it marks the client stopped and answers as if it had stopped it;
  the page names no failure but `AUDCLNT_E_NOT_INITIALIZED`.
- `Reset` (RESET): `AUDCLNT_E_NOT_STOPPED` while running;
  `AUDCLNT_E_BUFFER_OPERATION_PENDING` while a render buffer is checked
  out ("The client is currently writing to or reading from the buffer",
  D485); `S_FALSE` when nothing was written and the stream never started
  since `Initialize` or the last `Reset` ("the stream was already reset");
  else `S_OK`, with the position back to 0. **To check (r2
  `render-reset-*`):** `S_FALSE` for a fresh stream.

**4. Initialize's checks, in this order.**
1. Already initialised: `AUDCLNT_E_ALREADY_INITIALIZED`.
2. `pFormat` NULL: `E_POINTER`.
3. `ShareMode` other than `AUDCLNT_SHAREMODE_SHARED` (0) or
   `AUDCLNT_SHAREMODE_EXCLUSIVE` (1): `E_INVALIDARG`. **To check:** the
   page documents this code for IsFormatSupported only.
4. Exclusive mode: `AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED` ("The caller is
   requesting exclusive-mode use of the endpoint device, but [...]
   exclusive-mode use of the device" is not allowed). Exclusive mode stays
   unsupported (D477, the task's instruction 3): minwine never claims
   the device. **To check (r2):** none of the probe's lines asks it; a
   later probe line should.
5. Stream flags. Accepted: `EVENTCALLBACK`, `NOPERSIST`,
   `AUTOCONVERTPCM`, `SRC_DEFAULT_QUALITY`, `CROSSPROCESS` and the three
   `AUDCLNT_SESSIONFLAGS_*`. `NOPERSIST` changes nothing (minwine persists
   no session volume) and the session flags change nothing before slice 5.
   `SRC_DEFAULT_QUALITY` without `AUTOCONVERTPCM` is ignored, as its
   constant's text only defines it "when used with" that flag.
   `LOOPBACK` and `RATEADJUST` are left out (D477 item 1) and any unknown
   bit is refused: each answers `E_INVALIDARG`, and the first such
   request is logged once as `restriction wasapi-stream-flag absent: ...`.
   **To check (r2 `init-mix-loopback`, `init-mix-badflag`,
   `init-src-only`):** Windows' code for an unknown flag (E_INVALIDARG or
   `AUDCLNT_E_INVALID_STREAM_FLAG`) and `SRC_DEFAULT_QUALITY` alone.
6. The format: D484.
7. The endpoint: gone or absent is `AUDCLNT_E_DEVICE_INVALIDATED` (D486).

`AudioSessionGuid` is read when non-NULL (NULL is GUID_NULL, as the page
says) and kept in the client for slice 5's session objects. Slice 4 gives
it no other effect.

**5. The buffer and the periods.** The engine's period here is SDL's
device buffer: the relay wakes once per SDL callback (D475 item 7), and
each callback takes one device buffer (Task 31 slice 0: 1024 frames).
- *GetDevicePeriod.* The default period is the endpoint's SDL device
  buffer (from ENDPOINTS, D475 item 5) as a duration, rounded up to
  100 ns: 1024 frames at 48000 Hz is 213334. SDL reports a device format
  only when it has one; without it the period is 1024 frames at the mix
  rate (D484). The minimum period is the same figure: it is for
  exclusive mode, which is unsupported. `E_POINTER` only when both
  pointers are NULL, as the page says; a NULL one is skipped. **To check
  (r2 `period`):** Windows' figures (10 ms and 3 ms are common, and
  differ by design).
- *GetStreamLatency.* One period, fixed at `Initialize` for the client's
  life ("The value will not change for the lifetime"). It is SDL's buffer
  between the stream and PipeWire, **not a measurement** (D468 rules out
  presenting one); PipeWire's graph latency is not in it. **To check (r2
  `init-*` `latency=`).**
- *The size.* `hnsBufferDuration` is converted to frames of the stream's
  rate and rounded up ("rounds up the requested buffer size to the next
  integral number of frames"). The minimum is the period plus the stream
  latency, two SDL device buffers at the stream's rate: GetDevicePeriod's
  remarks say any duration "between 0 and the sum of the audio engine's
  period and device latency will have the same result". OPEN raises a
  smaller request to one SDL buffer (D474 item 1), so the granted size is
  never below it. Two buffers also keep SDL's resampler fed when the
  stream's rate differs from the device's (D473). `GetBufferSize` answers
  OPEN's granted capacity. Above two seconds OPEN refuses
  (`STATUS_INVALID_BUFFER_SIZE`), and `Initialize` answers
  `AUDCLNT_E_BUFFER_SIZE_ERROR`, the code the page gives for a duration
  out of range (D486 item 5). A negative duration is taken as 0.
  **To check (r2 `init-mix-*`, `init-mix-event-*`, `init-mix-negative`):**
  the sizes Windows gives, its answer above two seconds and for a negative
  duration.
- *hnsPeriodicity in shared mode* "can be nonzero only in exclusive mode.
  In shared mode, always set this parameter to 0." The page names no
  answer for a nonzero value, so it is ignored. In event-driven shared
  mode "the caller must set both hnsPeriodicity and hnsBufferDuration to
  0"; a nonzero duration is still taken as the minimum size, as without
  the flag. **To check (r2 `init-mix-periodicity`,
  `init-mix-event-periodicity-equal`, `init-mix-event-*`):** whether
  Windows refuses either (`AUDCLNT_E_BUFDURATION_PERIOD_NOT_EQUAL` names
  that case for exclusive mode).
- *GetCurrentPadding* is STATUS's padding (D468: "exactly Windows'
  written, not yet read by the engine").

**6. IAudioClient2.**
- `IsOffloadCapable(category, pb)`: `FALSE` and `S_OK`; NULL `pb` is
  `E_POINTER`. minwine has no hardware offload. The category is not
  checked. **To check (r2 `client3-offload`).**
- `SetClientProperties(p)`: NULL is `E_POINTER`; after `Initialize`
  `AUDCLNT_E_ALREADY_INITIALIZED` (the properties shape the stream
  `Initialize` makes); `cbSize` other than 12 (Windows 8's structure) or
  16 (with `Options`) is `E_INVALIDARG`; `bIsOffload` TRUE is
  `AUDCLNT_E_ENDPOINT_OFFLOAD_NOT_CAPABLE`; `Options` beyond
  `AUDCLNT_STREAMOPTIONS_RAW | MATCH_FORMAT` (ambisonics) is
  `E_INVALIDARG`. Otherwise the category and options are kept and change
  nothing: minwine applies no signal processing, so a raw stream is what
  every stream already is. **To check:** each refusal's code; the probe
  has no line for this method yet.
- `GetBufferSizeLimits(fmt, event, min, max)`: NULL pointers are
  `E_POINTER`; a format D484 refuses is answered as `Initialize` would;
  otherwise the minimum is item 5's minimum size and the maximum two
  seconds (D474), each as a duration rounded up. These are the bounds
  OPEN enforces. **To check:** Windows may answer only for offload; no
  probe line yet.

**7. IAudioClient3.** The engine's period cannot change: SDL chooses its
device buffer.
- `GetSharedModeEnginePeriod(fmt, ...)`: NULL pointers are `E_POINTER`; a
  refused format answers as `Initialize` would; otherwise the default,
  fundamental, minimum and maximum periods are all item 5's period in
  frames of the format's rate, rounded up. So the one period
  `InitializeSharedAudioStream` accepts is that one. **To check (r2
  `client3-engine-period`).**
- `GetCurrentSharedModeEnginePeriod(ppFormat, pPeriod)`: the mix format
  (a fresh `CoTaskMemAlloc` block the caller frees, as the page says) and
  the period in frames of the mix rate; NULL pointers are `E_POINTER`.
- `InitializeSharedAudioStream(flags, period, fmt, guid)`: flags other
  than `EVENTCALLBACK` (the page's one "supported" flag) are
  `E_INVALIDARG`; a period other than the one above is
  `AUDCLNT_E_INVALID_DEVICE_PERIOD` (documented); then it is `Initialize`
  in shared mode with a duration of 0, so the buffer is item 5's minimum
  ("The buffer size is computed based on the periodicity").

**Rules out.**
- Exclusive mode, offload, loopback capture and rate adjustment presented
  as supported.
- A latency presented as measured.
- An `IMMDevice`-activated client that follows the default device.
- Treating any "to check" choice above as Windows' behaviour in a test
  that compares with Windows.
