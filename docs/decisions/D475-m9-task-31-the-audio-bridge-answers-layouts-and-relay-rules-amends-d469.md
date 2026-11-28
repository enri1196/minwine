# D475. M9 Task 31: the audio bridge's answers, layouts and relay rules (amends D469)

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** D478, D482
- **Superseded by:** —

**Decision.** Task 31 slice 4 implemented window-bridge operation 114,
`AUDIO` (D469), in the runtime. D469 named the selectors and their
checks but left the answers' encoding, the status of each refusal, the
record layouts and some relay rules open. This entry settles them. The
exact argument slots and byte layouts are in `docs/abi.md`, "M9 audio
service". Everything else stands as D469 says.

**1. The answer.**
- The value's low 32 bits are the NTSTATUS. Some selectors put a count
  or a flag in the high 32 bits.
- The bridge's Win32 error is always 0. Every refusal, an unknown
  selector included (`STATUS_NOT_IMPLEMENTED`), is an NTSTATUS.
- Selectors with bad scalar arguments (a direction other than 0 or 1,
  unknown flags, a value too wide for its field) answer
  `STATUS_INVALID_PARAMETER` before anything else is touched.

**2. The status of each refusal.** Each stream-model error has one
status, so the guest DLLs (Tasks 32 to 34) can map it to their API's
HRESULT or MMRESULT:

| refusal | NTSTATUS | Windows analogue the DLL maps it to |
|---|---|---|
| no such stream, or a stale id | `STATUS_INVALID_HANDLE` | a released client |
| 64 streams open, or the relay could not be armed | `STATUS_INSUFFICIENT_RESOURCES` | `E_OUTOFMEMORY` |
| a data call of the other direction | `STATUS_INVALID_DEVICE_REQUEST` | `AUDCLNT_E_WRONG_ENDPOINT_TYPE` |
| the fixed endpoint went | `STATUS_DEVICE_REMOVED` | `AUDCLNT_E_DEVICE_INVALIDATED` |
| Reset while running | `STATUS_INVALID_DEVICE_STATE` | `AUDCLNT_E_NOT_STOPPED` |
| no such active endpoint, or no default | `STATUS_NO_SUCH_DEVICE` | `E_NOTFOUND` |
| the format | `STATUS_NOT_SUPPORTED`, reason in the high half | `AUDCLNT_E_UNSUPPORTED_FORMAT` |
| the capacity | `STATUS_INVALID_BUFFER_SIZE`, the minimum and maximum written | `AUDCLNT_E_BUFFER_SIZE_ERROR` |
| a write larger than the free space | `STATUS_BUFFER_TOO_SMALL`, the padding in the high half | `AUDCLNT_E_BUFFER_TOO_LARGE` |
| a bad gain or factor | `STATUS_INVALID_PARAMETER` | `E_INVALIDARG` |
| the staging buffer | `STATUS_NO_MEMORY` | `E_OUTOFMEMORY` |
| SDL refused | `STATUS_IO_DEVICE_ERROR`, logged | a generic failure (`E_FAIL`) |
| the audio part could not start | `STATUS_DEVICE_NOT_CONNECTED` (START only) | no endpoints |

The format reason codes are: 1 encoding, 2 channels, 3 rate, 4 a mask
with fewer speakers than channels, 5 a speaker SDL's layout lacks, 6 two
speakers in one place.

**3. Start on demand.** START, ENDPOINTS, NOTIFICATIONS, NOTIFY, FORMAT
and OPEN are each a "first audio request" (D467): the first of them
starts the audio part. The selectors that take a stream id do not,
because no stream exists before an OPEN. After a failed start:
- ENDPOINTS answers success with generation 0 and no endpoint;
- FORMAT and OPEN answer `STATUS_NO_SUCH_DEVICE`;
- the restriction is logged once (D472 item 3).

The runtime creates the process's stream table at that first request.

**4. Stream ids and the Start/Stop answers.** A stream id is
`StreamId::to_raw` (never 0). START_STREAM and STOP_STREAM put 1 in the
high half when the state changed. Windows needs that difference:
`IAudioClient::Start` on a running stream returns `AUDCLNT_E_NOT_STOPPED`,
and `Stop` on a stopped one returns `S_FALSE`.

**5. Endpoint records.**
- Each record has a fixed size, 560 bytes. The name is UTF-16 in 256
  units, NUL-terminated.
- A longer name is cut at 255 units, never inside a surrogate pair. The
  record also holds the full length, so a cut is visible.
- ENDPOINTS pages like DirectInput's lists: from index `first`, at most
  64 records a call, behind a header with the generation and the total.
- The whole answer is built first and written to the guest in one copy.

**6. Notifications.**
- NOTIFICATIONS moves the platform's queue into the process's own queue,
  which also holds 64 records. On overflow the oldest is dropped and the
  `lost` flag set (D467).
- It then copies at most `count` records in one guarded copy. A record
  leaves the queue only after that copy succeeded, so a bad buffer loses
  nothing.
- `lost` is reported in bit 63 and cleared by the answer that reports it.
- The NOTIFY event is signalled by the audio waker when the platform's
  queue holds a notification or a `lost` flag. Stream records alone do not
  signal it.

**7. The relay watches every stream.** D469 described the relay as the
path to the stream's NT event. It is also the only place that flushes a
drained playback stream (D473) and trims capture to its capacity (D468).
- Every stream therefore gets its watch at OPEN, with or without an
  event.
- If the watch cannot be armed (no reactor, or the reactor's poll limit),
  the OPEN is undone and answers `STATUS_INSUFFICIENT_RESOURCES`. A
  capture stream without its trim would break D468's memory bound.
- The watch ends at CLOSE and in `stop_platform`, before the platform
  stops (D469). After a CLOSE, a wake that was already being handled
  finds no stream, ends the watch and signals nothing.
- The relay signals the stream's event when the wake handler says so:
  a callback ran since the last wake, or the stream was found invalidated.
  The audio waker also signals the event of every stream named in a
  notice. This matches Windows' event-driven mode, where the event is set
  each time the engine has processed a buffer period.

**8. Copies.**
- WRITE copies the guest's frames once, inside the stream's write, before
  SDL sees them. A failed copy answers `STATUS_ACCESS_VIOLATION` and
  changes nothing (D468).
- READ refuses a null buffer before it takes anything from SDL. A buffer
  that fails during the copy loses those frames, answers
  `STATUS_ACCESS_VIOLATION`, and the next read reports a discontinuity
  (D474 item 4). The runtime does not probe the range first: a probe would
  touch up to the whole capacity a second time.
- OPEN writes its record after the stream is open and armed. If that
  write fails, the stream is closed again before the answer.
- GAIN refuses more than 8 factors before it reads any.

**9. Times.** The platform gives `CLOCK_MONOTONIC` nanoseconds. STATUS
answers them as performance-counter values, the counter that
`NtQueryPerformanceCounter` returns (10 MHz, counting from process start,
D53, D109). A time `t` becomes the counter now minus
`(monotonic now - t) / 100`, read together. A callback time of 0 (no
callback yet) stays 0. Windows' `IAudioClock::GetPosition` gives its
`pu64QPCPosition` in the same counter's units (100 ns), so Task 32 can
pass the value on.

**Rules out.**
- A Win32 error from operation 114.
- A notification lost to a guest buffer that could not be written.
- A stream without its relay.
- An unbounded copy: ENDPOINTS and NOTIFICATIONS copy at most 64
  records, WRITE and READ at most the capacity, GAIN at most 8 factors.
