# D482. M9 Task 32: the HRESULTs of operation 114's statuses (amends D475)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D486
- **Superseded by:** —

**Decision.** mmdevapi maps operation 114's refusals (D475 item 2) to
HRESULTs with one table, `wasapi::hresult`. A status gets an HRESULT here
only where a Microsoft Learn reference page of the WASAPI or MMDevice
method that meets it documents that code for that condition. The other
statuses are left **pending**. They are settled with the client half
(slice 4) against native probe run r2 (D477 item 2). Until then the DLL
answers them with `E_FAIL` and logs the status once
(`mmdevapi: operation 114 answered 0x...`), so the gap stays visible. D475's
third column proposed an analogue for every status; this entry keeps the
documented ones and holds back the rest.

| status (D475) | HRESULT | documented by |
|---|---|---|
| `STATUS_DEVICE_REMOVED` | `AUDCLNT_E_DEVICE_INVALIDATED` (0x88890004) | IAudioClient::Initialize, IAudioRenderClient::GetBuffer, IAudioClient::GetService ("The audio endpoint device has been unplugged [...]") |
| `STATUS_INVALID_DEVICE_STATE` | `AUDCLNT_E_NOT_STOPPED` (0x88890005) | IAudioClient::Reset ("The audio stream was not stopped") |
| `STATUS_INVALID_DEVICE_REQUEST` | `AUDCLNT_E_WRONG_ENDPOINT_TYPE` (0x88890003) | IAudioClient::GetService (a render client on a capture endpoint, or the reverse) |
| `STATUS_NOT_SUPPORTED` | `AUDCLNT_E_UNSUPPORTED_FORMAT` (0x88890008) | IAudioClient::Initialize ("The audio engine (shared mode) [...] does not support the specified format") |
| `STATUS_BUFFER_TOO_SMALL` | `AUDCLNT_E_BUFFER_TOO_LARGE` (0x88890006) | IAudioRenderClient::GetBuffer ("exceeds the available buffer space") |
| `STATUS_NO_SUCH_DEVICE` | `E_NOTFOUND` (0x80070490) | IMMDeviceEnumerator::GetDefaultAudioEndpoint ("No device is available") |
| `STATUS_INVALID_PARAMETER` | `E_INVALIDARG` (0x80070057) | the generic COM code every page lists for a bad argument |
| `STATUS_NO_MEMORY`, `STATUS_INSUFFICIENT_RESOURCES` | `E_OUTOFMEMORY` (0x8007000E) | every page's "Out of memory" |

Pending, each with the reason:
- `STATUS_INVALID_HANDLE` (a stale stream id): the client object tracks
  its own state, so the DLL should never send one. Which code it shows
  if it does is slice 4's.
- `STATUS_INVALID_BUFFER_SIZE`: `AUDCLNT_E_BUFFER_SIZE_ERROR` is
  documented for exclusive mode only. A shared-mode request below the
  minimum is raised to it, per Initialize's remarks. What Windows does
  above the maximum is r2's `init-*` lines.
- `STATUS_IO_DEVICE_ERROR` (SDL refused): no WASAPI page names a code
  for it.
- `STATUS_DEVICE_NOT_CONNECTED` (the audio part could not start): its
  mapping waits for r1, which shows what Windows answers with no audio
  service and no endpoint. `AUDCLNT_E_SERVICE_NOT_RUNNING` is a
  candidate, not a decision.
- `STATUS_ACCESS_VIOLATION`: the DLL hands operation 114 only its own
  buffers, so this is a DLL fault. The client half decides whether a
  guest buffer ever reaches the bridge directly.

`STATUS_NO_SUCH_DEVICE` from a client call (an `Initialize` on an
endpoint that went between `Activate` and `Initialize`) may need
`AUDCLNT_E_DEVICE_INVALIDATED` instead. The table maps a status alone;
slice 4 decides, with its own entry, whether that call site maps it
differently.

**Rules out.** An HRESULT for a pending status chosen without
documentation or native evidence; silent success for any refusal.
