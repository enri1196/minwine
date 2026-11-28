# D488. M9 Task 32: IAudioCaptureClient, capture packets and the capture clock (amends D483, D486)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D517, D519
- **Superseded by:** —

**Decision.** An audio client on a capture endpoint gives IAudioCaptureClient
through `GetService`. A *packet* is at most one engine period of the frames
operation 114's capture stream holds. `GetBuffer` copies the next packet
into the client's own buffer with one READ (D468, D475 item 8), and hands
out that buffer with the packet's flags, device position and query time.
`GetCurrentPadding` and `GetNextPacketSize` give the next packet's size, as
the pages require. The stream and session volumes of a capture stream are
applied by the DLL to its own copy. The capture clock counts the frames SDL
captured. This is slice 5 of Task 32, taken by the agent within the task's
instructions, from Microsoft Learn's pages "IAudioCaptureClient::GetBuffer",
"IAudioCaptureClient::ReleaseBuffer",
"IAudioCaptureClient::GetNextPacketSize" and "IAudioClient::GetCurrentPadding",
read on 2026-11-28. What they leave open is marked **to check** with the
`m9_wasapi_probe` line that settles it (D477 item 2: run r2 has the Scream
capture endpoint); the probe has not run yet.

**1. A capture client (amends D483 and D486 item 1).** Activation,
`Initialize`, the formats, the periods and the buffer size are D483's and
D484's in either direction: the mix format of a capture endpoint is built
from SDL's channel count for it, and OPEN asks for a capture stream.
`GetService(IID_IAudioCaptureClient)` on an initialised, live capture client
gives a new capture-client object that holds a reference on the client
(D486 item 2). D486 item 1's temporary `E_NOINTERFACE` for it, and its
restriction line, end. `IAudioRenderClient` on a capture client, and
`IAudioCaptureClient` on a render client, stay
`AUDCLNT_E_WRONG_ENDPOINT_TYPE`.

**2. Packets.** "At a particular time, the buffer might contain zero, one,
or more packets" (GetBuffer), and a packet "always consists of an integral
number of audio frames" (GetNextPacketSize). The pages give no size. The
next packet is the smaller of:
- the frames ready to read (STATUS's padding of a capture stream, D475);
- the engine period in the stream's frames (D483 item 5: SDL's device
  buffer at the stream's rate, rounded up), which is what one SDL callback
  delivers.

So no packet is longer than one period, and a short packet is handed out
rather than held back. **To check (r2 `capture-packet-min-max`,
`capture-packets`):** Windows' packet sizes.

**3. GetCurrentPadding and GetNextPacketSize (amends D483 item 5).** On a
capture client both answer the next packet's size: GetCurrentPadding's page
says that "for a shared-mode capture stream, the padding value [...]
specifies the number of frames of capture data that are available in the
next packet", that calling it "is equivalent to calling" GetNextPacketSize,
and that the packet GetBuffer then retrieves has exactly that length. A
packet kept by `ReleaseBuffer(0)` (item 5) is the next packet. A NULL
pointer is `E_POINTER`; the client's invalidation is
`AUDCLNT_E_DEVICE_INVALIDATED`. Render clients keep D483's padding.
**To check (r2 `capture-nextpacket-stopped`).**

**4. GetBuffer(ppData, pNumFramesToRead, pdwFlags, pu64DevicePosition,
pu64QPCPosition)**, under the client's lock, in this order:
1. `ppData`, `pNumFramesToRead` or `pdwFlags` NULL: `E_POINTER` (the page's
   list; the two positions may be NULL).
2. A packet still checked out: `AUDCLNT_E_OUT_OF_ORDER` ("A previous
   IAudioCaptureClient::GetBuffer call is still in effect"; "Two or more
   consecutive calls either to GetBuffer or to ReleaseBuffer are not
   permitted").
3. The client invalidated: `AUDCLNT_E_DEVICE_INVALIDATED`.
4. A packet kept by `ReleaseBuffer(0)`: the same packet again, with the
   same frames, flags and positions ("the next GetBuffer call will present
   the caller with the same packet").
5. Otherwise STATUS, then READ of the next packet's frames (item 2) into
   the client's buffer. No frame ready (or READ gives none):
   `AUDCLNT_S_BUFFER_EMPTY`, `*pNumFramesToRead` 0 and `*pdwFlags` 0;
   `ppData` and the positions are not written, as the page says. **To
   check (r2 `capture-getbuffer-empty`, `-frames-flags`):** whether
   Windows writes the flags then.
6. The packet is checked out: `S_OK` with the buffer, its frames and its
   flags.

*Flags* (`_AUDCLNT_BUFFERFLAGS`):
- `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY` (1) when READ reported its
  `DISCONTINUITY` bit: data was discarded before this packet (D468's trim
  past the capacity, D474 item 4's failed copy). The page: the flag
  "indicate[s] a glitch".
- `AUDCLNT_BUFFERFLAGS_SILENT` (2) is never set: nothing tells minwine that
  the device delivered silence. **To check (r2 `capture-silent`).**
- `AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR` (4) when the device position may be
  wrong (below).

*The device position* is "the number of audio frames from the start of the
stream" of the packet's first frame. It is STATUS's `captured` (the frames
SDL put into the stream since `Initialize` or the last `Reset`, discarded
ones included, D468) less its padding, read just before the READ. So a
discontinuity shows as a jump in the position. It is exact unless a trim
fell between that STATUS and the READ; so when READ reports a
discontinuity, a second STATUS is read, and if the position it gives
(`captured` less padding less the packet) differs, the packet carries
`TIMESTAMP_ERROR` and the second position.

*The QPC position* is the first STATUS's query time, in 100 ns units
(D475 item 9), as the render clock's (D486 item 3). It is the moment the
position was read, not the moment the first frame was recorded: SDL and
PipeWire give no capture time per frame (D468 rules out an estimated
one). **To check:** no probe line prints a capture time relation.

**5. ReleaseBuffer(NumFramesRead)**, under the client's lock:
- the packet's size: the packet is released, and the next `GetBuffer`
  reads a new one;
- 0 with a packet checked out: the packet stays in the client's buffer for
  the next `GetBuffer` ("If the number is 0, then the next GetBuffer call
  will present the caller with the same packet");
- any other value: `AUDCLNT_E_INVALID_SIZE` ("set to a value other than
  the data packet size or 0"), and the packet stays checked out;
- nothing checked out: `AUDCLNT_E_OUT_OF_ORDER` ("not preceded by a
  corresponding [...] GetBuffer call"), except `ReleaseBuffer(0)` right
  after a `GetBuffer` that answered `AUDCLNT_S_BUFFER_EMPTY`, which is
  `S_OK` ("The client has the option of calling or not calling
  ReleaseBuffer to release a packet of size 0");
- the client invalidated: `AUDCLNT_E_DEVICE_INVALIDATED` after those
  checks, the packet released.

**To check (r2 `capture-release-partial`, `capture-getbuffer-twice`,
`capture-release-without-get`).**

**6. Event-driven capture.** As D485 item 4: `SetEventHandle` gives the
client's event to the stream with EVENT, and the relay sets it after an
SDL callback delivered data (D475 item 7), "each time a buffer becomes
ready". No timer sets it. **To check (r2 `capture-wakes`).**

**7. Reset, Stop and threads.** `Reset` with a packet checked out is
`AUDCLNT_E_BUFFER_OPERATION_PENDING` (D483 item 3); otherwise RESET clears
SDL's queue and the client drops a kept packet. A capture client is
"dirty" (D483 item 3's `S_FALSE` rule) once started or once a packet was
read. `GetBuffer` works on a stopped stream, which keeps its data (D468).
The pages' same-thread rule is the program's, not enforced (as D485
item 5).

**8. The capture clock (amends D486 item 3).** On a capture client
`IAudioClock::GetPosition` gives STATUS's `captured` times `nBlockAlign`:
the frames SDL recorded into the stream, monotonic within an epoch and 0
after `Initialize` and `Reset`, with the same query time and the same
frequency (`nAvgBytesPerSec`). `IAudioClock2::GetDevicePosition` converts it
to SDL's device rate as for render. **To check:** no probe line reads a
capture clock.

**9. Volumes of a capture stream (amends D486 item 4).** Operation 114's
per-channel factors are applied by WRITE's copy only (D468), so GAIN
cannot attenuate a capture stream's frames. The DLL applies the capture
stream's volume (IAudioStreamVolume) and its session's volumes (D489) to
its own copy of each packet, sample by sample, before `GetBuffer` hands it
out, and sends no GAIN for a capture stream. A packet kept by
`ReleaseBuffer(0)` keeps the scaling it had. Every format operation 114
accepts is scaled in its own representation (8-bit unsigned around 128,
16-bit, packed 24-bit, 32-bit integer, float), rounded to nearest. **To
check:** no probe line sets a capture volume.

**Rules out.**
- A packet longer than one engine period, or a padding on a capture client
  other than the next packet's size.
- A capture position that skips discarded frames silently, or an estimated
  recording time.
- A capture volume the delivered samples do not show.
