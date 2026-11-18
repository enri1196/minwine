# D361. Synchronous waits without bound and flushes run on the io_uring reactor, where a cancel reaches them

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D363
- **Superseded by:** —

A synchronous request that can wait without bound is tried once on its
calling thread, without waiting, and if it would wait it is handed to the
io_uring reactor (D257). The calling thread then waits for the reactor's
completion and publishes it itself, as an immediate request (D255). This
covers a synchronous pipe end's read, `ConnectNamedPipe` on a synchronous
server end, and a synchronous directory change wait. A file's
`NtFlushBuffersFile` becomes an `fdatasync` in the ring, which the caller
waits for. On the reactor, each of these is a recorded, cancellable
request, so `NtCancelIoFileEx` and `NtCancelSynchronousIoFile` (D362) reach
it. The user chose this on 2026-11-17, after the full port was rejected on
measurement (D360).

**Why these.** The thread-hop cost that D360 measured, about 2 to 8 µs, is
noise next to a wait for a pipe writer, a client or a directory change, or
next to an `fdatasync`. The try on the calling thread keeps a read that
finds data, a listen that finds a client and a notify that finds changes
off the reactor. Programs call `CancelSynchronousIo` to unblock exactly
these calls: a thread stuck in `ReadFile` on a pipe, in `ConnectNamedPipe`,
or in `ReadDirectoryChangesW`.

**How it works.**

- *Prepare*, under the NT-layer lock: the checks of D255 as before; the
  request is recorded as cancellable and marked waited
  (`Requests::set_waited`), then submitted (its event is reset). The
  calling thread holds it.
- *Try*, on the calling thread, without the NT-layer lock, in the end's I/O
  mutex as before (a notify request takes none, D297): the readiness path
  the reactor already uses (`pipes::poll_ready`, D284). That is the
  nonblocking pipe read, `listen_ready` or the watch's `take`. If it
  completes, the request ends as before. If not, the thread waits for the
  descriptor's readiness itself for at most 1 ms (`CALLER_WAIT`) and tries
  again. A peer that answers within that bound wakes this thread directly,
  so the request never reaches the reactor (measured below). A cancel during
  that wait takes effect at the hand-off, at most 1 ms later.
- *Hand-off*, under the NT-layer lock again (`NtLayer::hand_off`): a cancel
  that came while the caller held the request
  (`CancelOutcome::Deferred`) ends it now with `STATUS_CANCELLED` and no
  transfer. Otherwise the request goes to the reactor with a waiter. If
  the reactor refuses it, the request fails with the reactor's status.
- *Wait*, without the NT-layer lock: the reactor's terminal completion
  (`NtLayer::complete_request`) goes to the waiter instead of being
  published from the reactor's thread. The caller publishes it under the
  NT-layer lock with D255's immediate rules: an error writes no
  `IO_STATUS_BLOCK`, and the event and the APC follow a status that is not
  an error. The cancel's own completion and retirement are D255's.
- *Lock order.* The hand-off takes the NT-layer lock while the caller holds
  a pipe end's I/O mutex. Nothing takes a pipe end's or a directory's I/O
  mutex under the NT-layer lock (the only such site, `share_position` at a
  handle export, is for files that are not pipe ends). A flush is handed
  off at prepare, under the NT-layer lock, and holds no I/O mutex, so a
  regular file's I/O mutex is never held while the NT-layer lock is taken.
- *Flush.* `Operation::Flush`, an `fdatasync` (`IORING_OP_FSYNC` with
  `IORING_FSYNC_DATASYNC`, as `sync_data` was). `IORING_OP_FSYNC` joins the
  ring's required opcodes and the doctor's (Linux 5.1, older than `READ`
  and `WRITE`). A flush touches no event of the file object (`Waited::
  file_event`), as before. It applies to a file object of either mode: the
  call waits, as it did. A pipe end's flush, which waits for the reader,
  stays on the blocking executor: the ring has no operation for it.

**The last close.** D255 asks a file object's live requests to cancel when
its last handle closes. A waited pipe read is excluded
(`Waited::close_cancels`): it keeps waiting, as the blocking executor's read
did, and ends with what the pipe gives it. A waited listen or notify request
keeps D255's rule, which ends it as before (`STATUS_PIPE_BROKEN` and
`STATUS_NOTIFY_CLEANUP` through D284's and D297's completion rules). A
flush is not cancelled either. The I/O manager is believed to make the last
close of a synchronous file object wait for its I/O in progress; the
fixture of D362 observes what Windows does (`close-returns-while-read-waits`)
and this rule follows that observation once it exists.

**What stays on the blocking executor.**

- Every regular-file transfer (D360, D312).
- A synchronous pipe write. A write blocked on a full pipe is not
  cancellable yet. D285's named pipe writes are already reactor requests
  for asynchronous ends; a synchronous end could reuse them later.
- A pipe end in nonblocking mode (D282: never waits).
- The standard streams and the null device.
- A thread waiting for an end's I/O mutex behind another thread's request
  is not cancellable while it waits for the mutex.
- Everything, with the ring disabled or failed (`MINWINE_IO_URING=off`):
  synchronous file objects never needed the ring (D257), and they still
  do not. The request is then not cancellable, as before.

**Not changed.** `FILE_SYNCHRONOUS_IO_ALERT`: the wait is not alertable,
as the blocking executor's never was. The ring still starts at its first
use; a synchronous pipe read, listen, notify or flush can now be that use.

**Measured.** Release builds of master (`870a257`) and this change, the
same guest programs, 10 rounds alternating the builds, median ns per
operation (`docs/m9-evidence/task10-sync-io-pipe-bench/`):

| workload | master | reactor at once | with the 1 ms caller wait |
|---|---|---|---|
| `pipe-ping-pong` | 5,214 / 5,194 | 9,152 | 4,598 |
| `pipe-stream` | 1,206 / 1,199 | 1,206 | 1,200 |
| `file-read-write` | 423 | 424 | — |
| `event-ping-pong` | 642 | 658 | — |

Both pipe workloads use synchronous handles. Handing a read to the reactor
as soon as it would wait cost 75 % on the round trip: the writer woke the
reactor, which woke the reader, where before the writer woke the reader
directly. With the caller's bounded wait, the round trip is no slower than
master. The previous blocking read rechecked its state on a timed poll;
this one polls once and reads without blocking. A read that finds data is
never on the reactor
(`a_synchronous_pipe_read_with_data_completes_on_its_thread_without_the_reactor`
checks that no ring completion happens). D312's file path does not change.

**Amends.** D255 (a synchronous request can be a cancellable executor
request whose caller waits; the last-close exception), D257 (the requests
the reactor takes, `Operation::Flush`, the required opcodes), D258 item 1 (a
synchronous request is found), D282 (a synchronous pipe end's read), D284
(a synchronous listen), D297 (a synchronous notify request), D95 (a file's
flush no longer runs in its I/O mutex).

**Rules out.** Publishing a waited request from the reactor's thread; a
cancel that frees a request the caller still holds; waiting on the reactor
for a call that completes now; handing a request to the reactor without
the caller's bounded wait (the 75 % round-trip cost above).

Evidence: `crates/runtime/src/io/tests.rs` (the sync and flush tests),
`crates/nt-layer/src/pending/tests.rs`, the conformance case
`m9_cancel_sync`, the Task 10 follow-up record in
`docs/m9-implementation-tasks.md`; D255, D257, D258, D360, D362.
