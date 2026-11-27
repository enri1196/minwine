# D471. M9 Task 31: the m9_audio_service fixture and its rules

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `tests/guest-progs/m9_audio_service.c` is Task 31's
self-checking guest fixture, case `tests/conformance/m9_audio_service`
under the `audio-loopback` profile (D470, D476). It drives window-bridge
operation 114 (`AUDIO`, D469, D475) directly through minwine's gate, as
the guest DLLs of Tasks 32 to 34 will. It checks the service's contract
from the guest's side; xtask checks the sound that reached the sink.

**Why no Windows run.** Operation 114 is the ledger's private
`audio-service-bridge`: no Windows export, no native counterpart. So the
case is `oracle = no` and has no `native-windows` profile, like
`m9_platform_video`. Each check is still justified by the Windows API
that Tasks 32 to 34 will build on it (WASAPI `IAudioClient`,
`IAudioRenderClient`, `IAudioCaptureClient`, `IAudioClock`) and the
status D475 maps to that API's answer. Run on Windows, the program finds
ntdll away from minwine's fixed base, prints a skip line and exits 0.

**Threads.** The guest makes every thread itself, with `CreateThread`,
as D469 requires:
- a *feeder* waits on the playback stream's event and refills it, as an
  event-driven WASAPI client does (`IAudioClient::SetEventHandle`, then
  `GetCurrentPadding` and `GetBuffer` for the free space);
- a *reader* waits on the capture stream's event and reads whatever is
  ready, as an `IAudioCaptureClient` loop does.

No host-initiated guest call is involved. A wait of 2 s with no signal is
a failure.

**The families.** Each prints `<family>: ok` or `FAIL <family> <detail>`.
The program ends with `m9 audio service: pass` or `fail`, and exits with
the number of failures (at most 255).
- *discovery.* START succeeds. ENDPOINTS, called twice, lists
  `minwine test sink` as an active playback endpoint and the default, and
  `minwine test mic` as an active capture endpoint and the default, with
  the same GUIDs and the same generation both times. Each direction has
  exactly one default. A page of one record gives the same total. Windows: an endpoint ID (`IMMDevice::GetId`) stays
  the same across enumerations, and `GetDefaultAudioEndpoint` names one
  endpoint per direction.
- *format.* FORMAT accepts 48000 Hz stereo F32 with the mask FL FR on the
  sink, 48000 Hz stereo S16 with no mask on the mic, and 44100 Hz stereo
  S16 on the default playback endpoint. It refuses, with
  `STATUS_NOT_SUPPORTED` and the reason code in the high half:
  - an ADPCM tag (reason 1, encoding);
  - 9 channels (reason 2);
  - 500 Hz (reason 3);
  - two channels with the mask FL alone (reason 4).

  The mic's GUID asked as a playback endpoint, and the sink's as a
  capture endpoint, answer `STATUS_NO_SUCH_DEVICE`. Windows: `IsFormatSupported` answers
  `AUDCLNT_E_UNSUPPORTED_FORMAT`, and an endpoint of the wrong direction
  is not found. The service never names a closest format (D469).
- *open.* A capacity of 3 s is refused with `STATUS_INVALID_BUFFER_SIZE`,
  stream id 0, and a minimum and maximum where the minimum is at most the
  maximum and the maximum is 2 s (96000 frames). A capacity of 200 ms
  (9600 frames) is granted at least that size. Windows:
  `IAudioClient::Initialize` answers `AUDCLNT_E_BUFFER_SIZE_ERROR` for a
  size out of range, and otherwise gives at least the size asked.
- *bounds.*
  - A WRITE of capacity + 1 frames into the empty stream is refused whole
    with `STATUS_BUFFER_TOO_SMALL` and padding 0 in the high half. STATUS
    then shows nothing written and one overflow. Windows: `GetBuffer` for
    more than the free space answers `AUDCLNT_E_BUFFER_TOO_LARGE` and
    gives no buffer.
  - Stream id 0, and an unknown selector, are refused
    (`STATUS_INVALID_HANDLE`, `STATUS_NOT_IMPLEMENTED`).
  - READ on the playback stream and WRITE on the capture stream answer
    `STATUS_INVALID_DEVICE_REQUEST`. Windows: `GetService` for the other
    direction's client answers `AUDCLNT_E_WRONG_ENDPOINT_TYPE`.
  - GAIN with 9 factors answers `STATUS_INVALID_PARAMETER`
    (`E_INVALIDARG`).
- *playback.* The stream is filled to its capacity, then started. The
  feeder writes a declared tone, left 880 Hz at 0.5 and right 1320 Hz at
  0.25, 600 ms in all, then stops writing. START_STREAM answers 1 in its
  high half, a second START_STREAM 0, and RESET while running answers
  `STATUS_INVALID_DEVICE_STATE`. Windows: Start on a running client
  answers `AUDCLNT_E_NOT_STOPPED`, and so does Reset while running.
  No underflow may be counted while the tone is being fed.
- *clock.* Every STATUS while playing must show:
  - epoch 0 and the running state;
  - `consumed` never decreasing and never above `written`;
  - `padding` equal to `written - consumed`;
  - the query time increasing, and between the program's own
    `QueryPerformanceCounter` readings around the call, give or take
    1 ms;
  - the callback time nonzero once a callback ran, not after the query
    time, and never lower than in the previous STATUS (each give or take
    the same 1 ms).

  The 1 ms covers the runtime's conversion between `CLOCK_MONOTONIC`
  and the counter (D475 item 9), whose own test allows 0.5 ms. The
  callback time needs it too. The service stores one callback's time and
  each STATUS converts it again, so a later STATUS can give the same
  callback a slightly lower value. The first run without that allowance
  failed on it, and the measured step back was 1 count (100 ns) at most.
  Task 32 decides whether `IAudioClock` clamps it. Windows:
  `IAudioClock::GetPosition` is monotonic, never ahead of what was
  written, and gives its QPC position in the performance counter's 100 ns
  units. The program prints none of these times.
- *underrun.* After the last write the stream runs dry while running.
  Within 2 s STATUS must show at least one underflow, some silent frames,
  padding 0 and `consumed` equal to `written` (D473's flush). Windows: a
  starved render stream plays silence, and `GetCurrentPadding` reaches 0.
- *lifecycle.* STOP_STREAM answers 1, a second answers 0. A silent WRITE
  of 4800 frames while stopped is accepted; over the next 100 ms
  `consumed` stays the same and the padding stays 4800. RESET then
  succeeds; STATUS
  shows epoch 1 with `written`, `consumed` and `padding` at 0 and the
  underflows kept (D474 item 3). After CLOSE the stale id answers
  `STATUS_INVALID_HANDLE`. Windows: `Stop` on a stopped client answers
  `S_FALSE`, a client may fill its buffer before `Start` (with
  `AUDCLNT_BUFFERFLAGS_SILENT` for silence), the position freezes while
  stopped, `Reset` sets it to 0 and drops what was queued, and a released
  client is gone.
- *capture.* A 48000 Hz stereo S16 stream on `minwine test mic`, 9600
  frames, is opened and started before the playback stream. The reader
  keeps every frame. xtask plays left 660 Hz at 0.5 and right 990 Hz at
  0.25, 500 ms, into `minwine mic feed` (`audio-inject`). The reader
  stops 300 ms after the tone ends, or fails after 12 s. When it stops it
  takes the stream's STATUS and stops the stream, so frames nobody reads
  any more are not trimmed into a discontinuity. The program then checks,
  per channel, the same relations as D476's analysis:
  - an onset;
  - the duration within 1115 frames of 500 ms;
  - the frequency from rising zero crossings, within 0.5 %;
  - the peak, measured 10 ms inside each end, within 0.25 dB;
  - silence (below 0.001) outside the tone, 5 ms clear of each edge;
  - no gap inside the tone.

  No read may report a discontinuity, since the reader keeps up.
  `delivered` must equal the frames read and never exceed `captured`.
  Windows: `IAudioCaptureClient::GetBuffer` sets
  `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY` only after lost data. The
  guest judges only its own capture (D470); the sink's monitor is judged
  by xtask.

**The case.** `m9_audio_service` declares `audio-loopback` as its
profile and release profile, and:
- `audio-record-ms = 4000`;
- the two expected tones, each starting 0 to 2000 ms after the case
  clock. The first runs put the onset at about 85 ms into the capture, so
  2000 ms leaves room for a slow start-up;
- the injection at 2500 ms. The capture stream starts before the playback
  stream, so a start-up that fits the playback window also has the
  capture running before the injection.

**Output.** Only family lines and the final line. No count, time, GUID
or name is printed, so the output, and with it `results.json`, is the
same on every run (D241).

**Rules out.**
- A Windows golden for operation 114.
- A host-initiated guest call to feed or drain a stream.
- Printing a latency, a time or a count.
- A guest check of the sink's monitor (that is xtask's capture).
