# D287. M9 Task 15 fix: native evidence of run r2, the quota rules confirmed and two recorded differences (amends D285)

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The native run r2 of this fix (run `43516296062`, windows-2025,
Windows Server 2025 Datacenter 24H2 build 10.0.26100.33674, runner image
`win25-vs2026 20261103.298.1`, built from `aac3713`; `m9_pipes.exe` sha256
`6facfb26…b3d6704`, `m9_pipe_quota_probe.exe` sha256 `2c99c5bb…6851bd5`;
both exit 0; evidence `docs/m9-evidence/task15-fix-r2-windows/`) confirms
every rule D285 marked "default" for named pipes, as minwine now implements
them, and shows two places where Windows does what minwine does not. Those
two stay recorded differences (below); nothing in D285's or D286's design
changes. Every socket of a named pipe now takes the host's largest send
buffer, not only a message pipe's (D284 gave it to message sockets only), so
a write that fits a large quota does not wait for the socket's room on a
host whose `wmem_max` allows it.

## Confirmed (the probe's lines, minwine prints the same)

- **When a pending write completes**: once what is unread of it, with what
  is queued before it, fits the quota. With a 4,096-byte quota and reads of
  512 bytes: a 4,097-byte write after 512 read, 10,000 after 6,144 (byte and
  message, overlapped and synchronous writers), 1 MB after all of it read
  in 65,536-byte reads; with a 1,000-byte quota and 100-byte reads, 1,001
  bytes after 100 and 2,000 after 1,000. A zero quota: after all 10 bytes
  (byte and message named pipes, as D283 saw for an anonymous one).
- **Every byte visible**: `PeekNamedPipe` reports the whole pending write
  (4,097; 10,000; 1,048,576; and 10,100 for two pending writes).
- **Order**: a second write pends behind the first; both complete once the
  reader reads the first message (`two-*`).
- **The reader's close** ends a pending write `ERROR_BROKEN_PIPE` (109,
  `STATUS_PIPE_BROKEN`) with `Information` 0, after reading nothing or part,
  synchronous or overlapped, byte or message; a server writing to a client
  that closes: the same.
- **`DisconnectNamedPipe`** ends a client's pending write
  `ERROR_PIPE_NOT_CONNECTED` (233, `STATUS_PIPE_DISCONNECTED`), 0.
- **A cancel** of a pending write ends it 995 (`STATUS_CANCELLED`) with
  `Information` 0; one that had already completed is not found.
- **`PIPE_NOWAIT`**: one byte more than free writes 0, exactly free writes
  whole, twice the quota writes 0, for byte and message, synchronous and
  overlapped named ends.
- **Messages of any size**: a 1 MB message over a 4,096-byte quota reads
  whole in one read; two threads writing 3,000-byte messages through one
  synchronous handle never interleave (100 of 100 whole).
- **Quotas per direction**: a client's write uses the server's inbound
  quota, the server's write its outbound quota (`asym-*`).

## Recorded differences (named pipes)

1. **A write that fits completes before its call returns on Windows**
   (`WriteFile` TRUE, also for 10,000 bytes into a pipe with a 10,000-byte
   read pending, and for 1 MB into a 1 MB quota). An overlapped write of an
   asynchronous end in minwine always pends on the reactor and completes a
   few microseconds later (D257, D286 detail 3): `ERROR_IO_PENDING` and then
   success with the same count. Its order and its bytes are Windows'.
2. **A cancel drops the unread part of the cancelled write on Windows**:
   after `CancelIoEx` of a pending 10,000-byte write, the reader finds none
   of it (`peek-after-cancel 0`, after reading nothing or 1,000 bytes of it;
   for a message, the rest of the message is gone and the next read is the
   next message). minwine cannot take bytes back out of a socket: the bytes
   a cancelled write had sent stay readable, and only those not yet sent
   are dropped (D285). A program that cancels a write and keeps the pipe
   sees more bytes than on Windows.

## Anonymous pipes (unchanged, D282 and D283)

The probe shows the same rules for anonymous pipes (`anon-*`: a pending
4,097-byte write fully visible, completion after 512 read, the close, the
cancel). minwine's anonymous pipe is a Linux pipe sized to the quota: the
reader sees at most the pipe's capacity of a pending write, a write
completes when it is all in the pipe (for 4,097 bytes in a 4,096-byte pipe,
after 4,096 read rather than 512), a quota that is not a page size rounds up
(1,000 behaves as 4,096), a zero quota buffers a page, and a cancel leaves
what was written. These stay the recorded differences of D282 and D283; the
probe's lines are their evidence.

It amends D285 by header (its defaults are now observed, its cancel
paragraph's open question is answered by difference 2).
