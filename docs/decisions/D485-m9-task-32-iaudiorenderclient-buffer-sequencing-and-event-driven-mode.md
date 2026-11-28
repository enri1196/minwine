# D485. M9 Task 32: IAudioRenderClient, buffer sequencing and event-driven mode

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D517
- **Superseded by:** —

**Decision.** IAudioRenderClient hands out a buffer that belongs to the
client, and `ReleaseBuffer` copies the released frames to operation 114
with one WRITE (D468, D475 item 8). `GetBuffer` and `ReleaseBuffer`
follow the sequencing Microsoft Learn's pages "IAudioRenderClient::GetBuffer"
and "IAudioRenderClient::ReleaseBuffer" document, read on 2026-11-28.
Event-driven mode gives the client's event to the stream with operation
114's EVENT (D478), so the event is set by the stream's relay when SDL
took data (D475 item 7), never by a timer. What the pages leave open is
marked **to check** with the `m9_wasapi_probe` line that settles it.

**1. The buffer.** `Initialize` allocates one block of the granted
capacity times the format's `nBlockAlign` (D483 item 5) on the process
heap, freed with the client. `GetBuffer` always answers its start.
`ReleaseBuffer(n, flags)` sends WRITE with those `n` frames, or with the
`SILENT` flag, which reads nothing and queues silence
(`AUDCLNT_BUFFERFLAGS_SILENT`: "the audio engine treats the data packet
as though it contains silence regardless of the data values"). The
guest's data are copied once, by the runtime, before SDL sees them. The
block is the DLL's own memory, so a WRITE never meets a guest buffer
that went away (D482's pending `STATUS_ACCESS_VIOLATION` stays a DLL
fault). **To check (r2):** nothing; where Windows' buffer lives is not
observable beyond the pointer, which the probe never prints.

**2. GetBuffer(NumFramesRequested, ppData)**, under the client's lock:
1. `ppData` NULL: `E_POINTER`.
2. A packet of non-zero size still checked out:
   `AUDCLNT_E_OUT_OF_ORDER` ("A previous IAudioRenderClient::GetBuffer
   call is still in effect").
3. The stream invalidated: `AUDCLNT_E_DEVICE_INVALIDATED` (D486).
4. 0 frames: `S_OK`, and `*ppData` is not written ("the method returns
   status code S_OK but does not write to the variable"). Nothing is
   checked out, so a following `GetBuffer` is allowed ("the client has the
   option of not calling ReleaseBuffer").
5. More than the capacity less STATUS's padding:
   `AUDCLNT_E_BUFFER_TOO_LARGE` ("exceeds the available buffer space
   (buffer size minus padding size)").
6. Otherwise the packet is checked out and `S_OK`.

On a failure `*ppData` is set to NULL, as the page says for
`AUDCLNT_E_BUFFER_ERROR`. **To check (r2 `render-getbuffer-*`):** what
Windows leaves in `*ppData` for the other failures, and the order of the
checks. `AUDCLNT_E_BUFFER_ERROR` and `AUDCLNT_E_BUFFER_SIZE_ERROR` are
exclusive mode's and never answered. A Reset runs whole under the
client's lock, so `AUDCLNT_E_BUFFER_OPERATION_PENDING` is never answered
here.

**3. ReleaseBuffer(NumFramesWritten, dwFlags)**:
1. `dwFlags` with any bit but `AUDCLNT_BUFFERFLAGS_SILENT` (2):
   `E_INVALIDARG` ("dwFlags is not a valid value").
2. 0 frames: `S_OK`, and any checked-out packet is released unused ("the
   client can always call ReleaseBuffer to release 0 frames"; "the method
   treats the portion of the buffer represented by the packet as unused").
3. Nothing checked out: `AUDCLNT_E_OUT_OF_ORDER` ("This call was not
   preceded by a corresponding call to GetBuffer").
4. More than were checked out: `AUDCLNT_E_INVALID_SIZE` ("exceeds the
   NumFramesRequested value").
5. The stream invalidated: `AUDCLNT_E_DEVICE_INVALIDATED`.
6. Otherwise WRITE with the first `NumFramesWritten` frames: a *partial
   release* (fewer frames than requested) is accepted, as the parameter
   allows ("must be less than or equal to the size of the data packet").
   The rest of the packet is unused.

A refusal at steps 1, 3 or 4 leaves the packet checked out, so the
client can release it correctly. A WRITE that operation 114 refuses
releases the packet and answers through D482 and D486. **To check (r2
`render-release-*`):** the order, and what stays checked out after a
refused release.

**4. Event-driven mode.**
- `SetEventHandle(h)`: `AUDCLNT_E_NOT_INITIALIZED` before `Initialize`;
  `AUDCLNT_E_EVENTHANDLE_NOT_EXPECTED` when the client was not initialized
  with `AUDCLNT_STREAMFLAGS_EVENTCALLBACK` ("The audio stream was not
  initialized for event-driven buffering"); `E_INVALIDARG` for NULL or a
  handle EVENT refuses ("eventHandle is NULL or an invalid handle", D486
  item 5). Otherwise EVENT sets the stream's event. A second call
  replaces the first (D478). It is allowed on an invalidated stream, so
  the client can be woken to see the loss.
- `Start` without an event, on an event-driven client:
  `AUDCLNT_E_EVENTHANDLE_NOT_SET` (D483 item 3).
- *When the event is set.* Operation 114's relay sets it after an SDL
  callback took data from the stream, and once when the stream is found
  invalidated (D475 item 7). That is the page's "each time a buffer
  becomes ready for the client to process": a wake means SDL took frames,
  so `GetCurrentPadding` has dropped. While the stream is stopped SDL's
  logical device is paused (D468), so no callback runs and the event is
  not set. No timer in the DLL or the runtime sets it.
- The DLL keeps no handle: EVENT keeps the event object (D478), so the
  client may close its handle.
- **To check (r2 `render-seteventhandle-*`, `render-events*`,
  `render-event-*`):** a second SetEventHandle, NULL's code, and the
  cadence (Windows wakes every engine period, minwine every SDL device
  buffer).

**5. Threads.** The pages ask that "a GetBuffer call and its corresponding
ReleaseBuffer call must occur in the same thread". minwine does not
enforce it: the checkout belongs to the stream, under the client's lock,
so a release from another thread is still sequenced correctly.

**Rules out.**
- A timer signalling the client's event, or an event without data taken.
- Handing operation 114 a guest buffer directly.
- Truncating a release: a WRITE is whole or refused (D468).
