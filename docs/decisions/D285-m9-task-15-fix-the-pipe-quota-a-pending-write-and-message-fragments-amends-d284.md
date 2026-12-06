# D285. M9 Task 15 fix: the pipe quota, a pending write and message fragments (amends D284)

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D286, D287, D728
- **Superseded by:** —

**Decision.** A write to a named pipe end now follows the pipe's quota, not
the host's socket buffer: it completes before its call returns when it fits
in the free quota of its direction, and otherwise pends (an overlapped end)
or blocks (a synchronous end) until enough of it has been read, while every
byte of it is already visible to the reader. minwine enforces this by
counting the bytes in flight itself, in memory shared by every process that
holds an end of the instance; the socket only carries the bytes. A message
of any size is accepted: a message longer than 65,536 bytes travels as
several socket records, each with a header byte, and the reader puts it back
together, so a reader still sees one message, `ERROR_MORE_DATA` (234) and
the rest of a message exactly as D284 describes. This closes two differences
D284 recorded (a write larger than the quota completed into the socket
buffer; a message was capped at `net.core.wmem_max` with
`STATUS_INVALID_PARAMETER` above it). Anonymous pipes keep D282 and D283.

## Native evidence

"Observed" below names one of these native runs, all on `windows-2025`
(Windows Server 2025 Datacenter 24H2, build 10.0.26100.33674, runner image
`win25-vs2026 20261103.298.1`):

- fix r1: run `43478367267`, built from `0a302c8`, `m9_pipe_quota_probe.exe`
  sha256 `396a9548…69db974e`; evidence
  `docs/m9-evidence/task15-fix-r1-windows/`. The probe stopped after its
  25th line and the run killed it at 300 s: it queried a synchronous write
  end (`FilePipeLocalInformation`) while another thread's write on that end
  was blocked, and Windows serializes every request of a synchronous file
  object, so the query waited behind the write and the reader never read.
  Its 25 lines stand; the fixed probe runs again with the fixtures (the
  second native run of this fix), and every rule below marked "default" is
  checked by it. A disagreement is a new entry amending this one.
- step 2 r1: run `43435019002` (D284), the 10,000-byte message.
- step 1 r2 and r3: runs `43420856967` and `43429121956` (D283, the
  `m9_uring_pipe` fixture).

## Windows' rules

- **A write that fits completes at once.** A pipe with a 4,096-byte quota
  and nothing queued took writes of 2,048 and 4,096 bytes before the call
  returned, and the writer's `WriteQuotaAvailable` became 2,048 and 0
  (observed, fix r1, a `CreatePipe` pipe). "Fits" is: the bytes already
  queued in that direction plus this write are at most the quota.
- **A larger write pends**, and every byte of it is visible to the reader at
  once: a 4,097-byte write into the empty 4,096-byte pipe was still pending
  at 200 ms while `PeekNamedPipe` and the reader's `ReadDataAvailable` both
  reported 4,097 (observed, fix r1); a 10,000-byte message on a 4,096-byte
  message pipe pended (still at 300 ms) with `PeekNamedPipe` reporting
  10,000 available and 9,997 left of the message after a 3-byte peek, and
  one 20,000-byte read took all 10,000 (observed, step 2 r1); a 20,000-byte
  overlapped write of an asynchronous anonymous pipe pended until read
  (observed, step 1 r3).
- **It completes with success and its whole count** once the reader has read
  enough (observed: 10,000 for the message). When exactly: once the part of
  it the reader has not read, with everything queued before it, fits in the
  quota (default; the probe's "done-after" lines measure it, reading in
  512-byte steps).
- **The reader closes** while a write pends: the write ends
  `STATUS_PIPE_BROKEN` (109; observed for an anonymous end, D283). Its
  `Information`: 0 (default).
- **A cancel** (`CancelIoEx`, D258) of a pending write ends it
  `STATUS_CANCELLED` (995) with `Information` 0 (default). What the reader
  can still read afterwards is not observed (the probe prints it).
- **`DisconnectNamedPipe`** with a client write pending ends that write
  `STATUS_PIPE_DISCONNECTED` (233; default, as D284's pending read).
- **`PIPE_NOWAIT`**: a write that does not fit in the free quota writes
  nothing and returns success with 0; one that fits is written whole
  (observed for anonymous ends, D283; default for named ends, byte and
  message type alike).
- **A zero quota** buffers nothing: a write completes only once all of it is
  read (observed for an anonymous end, D283; default for named ends).
- **A message has no size limit** besides the quota rules (documented:
  `CreateNamedPipeW`'s buffer sizes are advisory; observed for 10,000 bytes
  over a 4,096-byte quota).

## How minwine enforces the quota (a choice)

Not with the socket's buffer: Linux charges a socket's send buffer by kernel
bookkeeping (`skb` true size), not by payload bytes, and its limit is the
host's `wmem_max`, so a buffer sized to the quota would neither be exact nor
the same on two hosts. Instead:

- **The flow block.** Each instance slot of a named pipe has a 64-byte block
  in its pipe's `lock` file (D284), at offset 16,384 + 64 × slot, mapped
  shared (`sys::shm::SharedMap`) by every end of the instance in every
  process: the generation of the connection it counts (the slot's listening
  generation), then for each direction (client to server, server to client)
  `sent` and `consumed` (payload bytes, `u64`), a wake word `seq` and a
  `waiters` count (`u32`), the serial of the last fragmented message and the
  serial of a message cut short (`u32`). The server end resets the block
  before its socket listens (creation and every `ConnectNamedPipe` after a
  disconnect), so a client always meets a block of its own connection; an
  update checks the generation first. The `lock` file is extended to 32 KiB
  under the creation mutex.
- **A write** of N payload bytes takes its end `E = sent + N` (added to
  `sent` before its first byte is sent), sends every byte into the socket as
  fast as the socket takes it (waiting only for the socket's room), and
  completes when `E − consumed ≤ quota` of its direction (the server's
  inbound quota for a client's write, its outbound quota for its own). A
  read adds the bytes it delivers to its caller to `consumed`, then bumps
  `seq` and wakes the waiters (`FUTEX_WAKE` on the shared word, only when
  `waiters` is not 0). Bytes a reader holds as the rest of a message are not
  consumed until delivered. A writer waits: a synchronous end on the
  blocking executor outside the NT-layer lock (D95), on the shared futex
  with a 50 ms bound after which it checks the other end again; an
  asynchronous end on the reactor (D257), with an io_uring `FUTEX_WAIT` on
  the same word when the kernel has the opcode (Linux 6.7 and later) plus a
  50 ms recheck, else a recheck timer (1 ms doubling to 16 ms).
- **Ends and wake-ups.** The last close of an end, `DisconnectNamedPipe` and
  a listen bump both directions' `seq` and wake their waiters; a writer that
  wakes and finds the other end gone ends `STATUS_PIPE_BROKEN`, or
  `STATUS_PIPE_DISCONNECTED` after a disconnect (D284's rules). A process
  that dies is found by the 50 ms recheck (its socket ends).
- **What follows from it.** `PeekNamedPipe`'s available count and
  `ReadDataAvailable` are `sent − consumed` of the reader's direction, so the
  bytes of a pending write count before they all reach the socket (as
  observed); `WriteQuotaAvailable` of a named end is its quota minus that
  direction's bytes in flight (closes D284's "reports its quota");
  `PIPE_NOWAIT` writes compare the write with the free quota;
  `FlushFileBuffers` of a named write end waits outside the NT-layer lock
  until `consumed` reaches `sent` or the other end goes (closes D284's
  "returns at once"; documented: it waits until the reader has read all).
- **Transfer.** A named client end transferred to a child (record kind 12,
  D282, D284) now carries its pipe's directory key, slot and generation
  (flags bit 5); the child opens the same `lock` file, so it reads and writes
  the same flow block, and it now tells a disconnect from a close as the
  parent does (closes D284's "a transferred client reads a disconnect as a
  close"). A child that cannot open the directory refuses the record
  (`STATUS_NOT_SUPPORTED`, D276 point 1): an end that cannot count would
  leave its peer's writer waiting for ever.
- **Cancel.** A cancelled write that has not sent all its bytes stops
  sending and takes its unsent bytes off `sent`; the bytes already sent stay
  readable (a Linux socket cannot take them back; whether Windows drops the
  unread part of a cancelled write is what the probe's `cancel` lines
  show). A cancel of a write that has sent everything ends its wait.
- **The fast path.** A write that fits is one atomic read of `consumed`, one
  atomic add to `sent` and the `send`; a read adds one atomic add, one
  increment and one load of `waiters` (a `FUTEX_WAKE` system call only with a
  waiter). Measured with the new common workloads `pipe-ping-pong` and
  `pipe-stream` (Task 15 execution record).

Anonymous pipes are unchanged (D282, D283): their Linux pipe, sized by
`F_SETPIPE_SZ` to the quota rounded up to a power-of-two number of pages,
already makes a blocking write return once what is left of it fits in the
pipe (the same rule for a page-sized quota); the recorded differences stay:
the reader sees at most the pipe's capacity of a pending write (observed
4,097 on Windows), and a quota that is not a page size rounds up.

## Message fragments (the wire format of a message pipe)

Every record of a message socket (`SOCK_SEQPACKET`, D284) starts with a tag
byte, so no record is mistaken for another kind:

- `M` (0x4D), then the whole message, 0 to 65,536 bytes (an empty message is
  the one byte `M`);
- `F` (0x46), the message's total length (`u64`, little endian), the
  message's serial (`u32`, the writer's direction counter in the flow
  block), then its first 65,536 bytes: the first record of a longer message;
- `C` (0x43) and up to 65,536 more bytes: a continuation;
- `A` (0x41) alone: the message in progress ends here (its writer was
  cancelled or failed before sending all of it).

The reader keeps, as D284's rest of a message, the bytes of the current
message it has taken from the socket but not delivered and the count still
in the socket. A message read returns once it has its caller's length or the
whole message: `STATUS_BUFFER_OVERFLOW` (234) with the buffer filled and the
rest kept, or success with the whole message; it waits for continuations
(they come: the writer sends whatever the socket has room for, whatever the
quota). A byte read of a message pipe reads across messages and strips the
headers. A record other than `C` or `A` while a message is incomplete, or
the flow block's cut serial equal to the message's serial, ends that
message as an `A` does (the `A` record of a cancel that met a full socket
follows later and is skipped). A peek reports the message length from the
`F` header.

**The lock rule.** One message's records are sent by one writer at a time:
a synchronous end's writes are serialized by its file object's I/O mutex
(D95, as Windows serializes a synchronous file object), an asynchronous
end's by the reactor, which lets a write of an end send only after the
previous write of that end has sent all its bytes (it may still be waiting
for the reader); between processes sharing an end, a write of a message
longer than 65,536 bytes holds an open-file-description lock byte of the
pipe's `lock` file for its slot and direction until its last record is sent
(a crash releases it).

## What this rules out

A socket buffer as the quota; a write reported complete before the quota
allows it; a message size limit below the quota rules; a fragment of one
message read as a message, or two messages' fragments interleaved; a pipe
writer waiting under the NT-layer lock; a reader that delivers part of a
message as a whole one.

Rests on D255, D257, D258, D263 (completion and publication), D264 and D284
(the zero-length read, unchanged), D95, D89, D92, D93, D272 (the shared
memory and OFD locks), D276.
