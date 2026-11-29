# D514. M9 Task 33: the waveOut stream half, headers, callbacks and position, from native run r4 (amends D500)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A waveOut stream keeps the program's `WAVEHDR`s in a queue
of its own, feeds their bytes to its IAudioClient on the winmm worker
thread (D513 item 2) as the client's buffer has room, and returns each
header (`WHDR_DONE`, then the callback) only once the played position,
the frames written less the client's padding, has passed its last frame
(D500 item 4: never from a timer). Every rule below is r4's answer
(D513's evidence, cited as "r4 `<name>`") except where marked **to check**.
The logic is in `crates/winmm` (`wave`), host-tested; the guest DLL reads
and writes the headers and makes the COM calls. Taken by the agent as
Task 33's slice 4 under D500 and D504, with D513.

**1. Headers.** `WAVEHDR` is 48 bytes; `dwFlags` at 24 (`WHDR_DONE` 1,
`WHDR_PREPARED` 2, `WHDR_BEGINLOOP` 4, `WHDR_ENDLOOP` 8, `WHDR_INQUEUE`
0x10).
- `waveOutPrepareHeader`: the handle first (D510); then a NULL header or a
  size below 48 `MMSYSERR_INVALPARAM` (r4 `hdr-prepare-null 11`,
  `-size-small 11`, `-size-0 11`; a larger size is accepted,
  `-size-big 0`); a header that is already prepared answers 0 and changes
  nothing (`hdr-prepare-twice 0`, flags 0x2); a header with `WHDR_INQUEUE`
  set and not prepared `MMSYSERR_INVALPARAM`, flags untouched
  (`hdr-prepare-preset-flags 11`, `hdr-flags-after-prepare-preset
  0x80000011`; which of the preset bits Windows refuses is not separated,
  minwine takes `WHDR_INQUEUE`, to check); otherwise `WHDR_PREPARED` is
  added and every other bit kept (`loop-flags-after-prepare 0xe`). A NULL
  `lpData` or a zero length is accepted (`hdr-prepare-null-data 0`,
  `-zero-length 0`). `lpNext` and `reserved` are left as they are
  (`hdr-lpnext-after-prepare untouched`, `hdr-reserved-after-prepare
  untouched`).
- `waveOutUnprepareHeader`: the header first (D510): NULL or short
  `MMSYSERR_INVALPARAM`; not prepared: `MMSYSERR_INVALPARAM` when
  `WHDR_INQUEUE` is set (`hdr-unprepare-preset 11`), else 0
  (`hdr-unprepare-never-prepared 0`, `-not-prepared 0`); then the handle;
  queued `WAVERR_STILLPLAYING` (`hdr-unprepare-while-queued 33`);
  otherwise `WHDR_PREPARED` is cleared and `WHDR_DONE` kept
  (`hdr-flags-after-unprepare 0x1`).
- `waveOutWrite`: the header first: NULL or short `MMSYSERR_INVALPARAM`
  (`hdr-write-size-small 11`), not prepared `WAVERR_UNPREPARED`
  (`hdr-write-unprepared 34`, `-after-unprepare 34`); then the handle;
  already queued `WAVERR_STILLPLAYING` (`hdr-write-while-queued 33`);
  otherwise `WHDR_DONE` is cleared and `WHDR_INQUEUE` set
  (`hdr-flags-after-write 0x12`); a header written again after it was done
  plays again (`hdr-write-done-again 0`). Playback starts unless the
  stream is paused.
- A returned header has `WHDR_INQUEUE` cleared and `WHDR_DONE` set before
  its callback runs (`hdr-flags-after-done 0x3`,
  `cb-function-h0-flags-in-done 0x3`); `dwUser` is never touched
  (`hdr-user-after-done same`).
- *Ownership.* While a header is queued winmm links the queue through its
  `reserved` field, which Windows also changes while it owns the header
  (`hdr-reserved-after-done changed`; `lpNext` stays untouched,
  `hdr-lpnext-after-write untouched`); minwine writes 0 there when it
  returns the header (Windows' value is not observed, to check). The
  positions where headers end are kept in winmm's own table of 64 entries
  per stream, so the feed waits while 64 written headers are not yet
  played.

**2. Feeding and `WOM_DONE`.** The bytes of consecutive headers form one
stream; a frame may span two headers. When the queue runs out in the
middle of a frame, that partial frame is dropped (r4
`hdr-pos-delta-unaligned-length 8820` for a header of 8,821 bytes). A
zero-length header is done once everything before it has played
(`hdr-done-zero-length yes`). The client is a shared-mode, event-driven
IAudioClient with a 100 ms buffer, refilled at each of its events. A
fixed client's `AUDCLNT_E_DEVICE_INVALIDATED` is D513 item 9's loss.

**3. Loops.** Entering a header with `WHDR_BEGINLOOP` while no loop is
open opens one with `max(dwLoops, 1)` passes (`loop-loops0 done plays=1`);
finishing a header with `WHDR_ENDLOOP` while a loop is open goes back to
its first header until the passes are used (`loop-begin-end-3 ... plays=3`,
`loop-two-headers-plays 4` for two headers and 2 passes). `WHDR_ENDLOOP`
with no open loop is ignored (`loop-end-only-5 done plays=1`). A loop that
never meets `WHDR_ENDLOOP` plays once and its headers are not returned
until a reset (`loop-begin-only-5 missing plays=1`). No header of an open
loop is returned before the loop ends (`loop-two-headers-done-ms h0:90
h1:90`). A `WHDR_BEGINLOOP` inside an open loop is ignored (to check).
`waveOutBreakLoop` makes the pass being fed the last one: the loop's
blocks play to the end, then playback continues (`breakloop-to-done done`;
the page); with no loop it answers 0 and does nothing
(`breakloop-idle 0`).

**4. Reset, pause, restart, close.**
- `waveOutReset`: stops the client, returns every queued header in queue
  order with `WHDR_DONE` and its callback before it returns (r4
  `hdr-flags-after-reset-* 0x3`; `cb-function-trace ... done:inst:h2
  done:inst:h3 |reset-returned`), sets the position to 0
  (`hdr-pos-after-reset 0`), unpauses and starts the client again
  (`reset-unpauses yes`, `hdr-write-after-reset 0` then done); with nothing
  queued it answers 0 (`hdr-reset-idle 0`).
- `waveOutPause` stops the client and freezes the position; again
  answers 0 (`pause-first 0`, `pause-second 0`, `pause-pos-while-paused 0`,
  `pause-mid-position stable`); headers written while paused stay queued
  (`pause-flags-h0-while-paused 0x12`). `waveOutRestart` starts it again,
  0 when not paused (`restart-paused 0`, `restart-not-paused 0`).
- `waveOutClose` with a queued header is `WAVERR_STILLPLAYING`
  (`hdr-close-while-queued 33`); otherwise the client is stopped and
  released, `WOM_CLOSE` delivered, and the handle invalid
  (`hdr-close-twice 5`, `hdr-prepare-closed-handle 5`). No callback of a
  stream runs after its `waveOutClose` returns.
- *The tail.* minwine's played position is what SDL took (D468, D486),
  not what left the speaker: SDL's resampler and device buffer still hold
  the last ~25 ms when the last header is returned. So `waveOutClose`
  waits until 60 ms have passed since the position last moved before it
  stops the client (at most 60 ms, nothing when the stream was paused or
  idle): without it the first fixture run lost 1,155 frames of the 440 Hz
  tone (`target/m9/task-33/logs/s4-m9check-waveout-2.log`). Windows' engine
  position already counts played audio, so its close loses nothing
  audible; `waveOutReset` stops at once on both.

**5. Position (`waveOutGetPosition`).** The handle first; a NULL `pmmt`
`MMSYSERR_INVALPARAM` (`pos-null 11`); a size below the 12-byte MMTIME
`MMSYSERR_ERROR`, nothing written (`pos-size0 1`, `pos-size4 1`;
`pos-size16 0`; sizes 5 to 11 to check). `TIME_SAMPLES` answers frames;
every other `wType` (`TIME_MS`, `TIME_BYTES`, `TIME_SMPTE`, `TIME_MIDI`,
`TIME_TICKS`, 0, 64) answers `TIME_BYTES` (`pos-1 0 type=4`, `pos-2 0
type=2 v=4410`, `pos-8 0 type=4`, ...). The value is the played frames
since the open or the last reset, monotonic, as a DWORD that wraps
(frames × block align for bytes); it advances in steps of the client's
consumption (Windows: about 10 ms, `pos-granularity ... minstep=1768`) and
counts each loop pass.

**6. Callbacks.** `WOM_OPEN` 0x3BB, `WOM_CLOSE` 0x3BC, `WOM_DONE` 0x3BD
(the `MM_WOM_*` window messages have the same values).
- `CALLBACK_FUNCTION`: `waveOutProc(hwo, msg, dwInstance, p1, p2)`;
  `WOM_OPEN` on the caller's thread inside `waveOutOpen`, after `*phwo` is
  written (`cb-function-trace open:inst:0:0:caller:in-open`,
  `cb-function-open-handle same`); `WOM_DONE` with the header in `p1` on
  another thread (`done:inst:h0:0:other`), minwine's worker; `WOM_CLOSE` on
  the caller's thread inside `waveOutClose` (`close:inst:0:0:caller
  |close-returned`); `p2` always 0.
- `CALLBACK_WINDOW`: `PostMessageW(hwnd, MM_WOM_*, hwo, header or 0)`,
  posted, the open one before `waveOutOpen` returns
  (`cb-window-trace open:h:0:posted ...`); a NULL window posts nothing.
- `CALLBACK_THREAD`: `PostThreadMessageW(tid, MM_WOM_*, hwo, header or 0)`
  (`cb-thread-trace ... :nohwnd`).
- `CALLBACK_EVENT`: `SetEvent` at open, for each done header, and at close
  (`cb-event-after-open signaled`, `-done-wakes 2`, `-after-reset
  signaled`, `-after-close signaled`).
- Order: `WOM_OPEN`, then one `WOM_DONE` per header in queue order, then
  `WOM_CLOSE`. Program callbacks never run under winmm's lock; a callback
  that calls waveOut functions is served inline on the worker (the
  page forbids it; Windows deadlocks, minwine does not).

**Amends D500.** Item 4 keeps its rule (position and `WOM_DONE` from the
written frames less the padding); its "to check" `TIME_*` substitution is
settled above. Item 1's function callbacks are delivered as item 6 says
(open and close on the caller's thread, done on the worker), which r4
settles.

**Still to check:** the bit `waveOutPrepareHeader` refuses; `reserved`'s
value after done; nested loop starts; MMTIME sizes 5 to 11.

**Rules out.**
- Completing a header before its last frame played, or out of queue order.
- A callback after `waveOutClose` returned, or under winmm's lock.
- Writing to `lpNext`, `dwUser` or the program's data buffers.
