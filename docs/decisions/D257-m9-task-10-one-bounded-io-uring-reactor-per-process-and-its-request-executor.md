# D257. M9 Task 10: one bounded io_uring reactor per process, the second executor of pending requests

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D282, D284, D289, D361, D392, D722, D723, D869, D1657
- **Superseded by:** —

Each process gets one io_uring ring of 256 submission entries, owned by one
runtime thread (`minwine-io`), which runs every read or write of an
asynchronous file object as a pending request of D255 and answers readiness
polls for descriptors the runtime owns. The ring and every `unsafe` call
live in `crates/sys/src/uring.rs` (D92): a `Ring` that owns the staging
buffer and keeps the descriptor of each operation from its submission to
its completion, so its safe interface cannot free memory the kernel still
uses. The reactor (`crates/runtime/src/io.rs`) is safe Rust; it reaches the
NT layer only through the `pending::Executor` trait (submit, cancel) and
the gateway's publication under the NT-layer lock. D255 is unchanged: this
entry is its "second executor".

**Ring and thread.** 256 SQ entries, the kernel's default CQ of 512. At
most 256 operations are in the ring at once (data, cancel, poll and the
wake poll together), so the CQ can never overflow; the kernel's
`IORING_FEAT_NODROP` is a second line, and a CQ-overflow flag seen on the
ring is drained before the next submission. No `IORING_SETUP_*` flag is
set: SQPOLL, IOPOLL, registered buffers and files, provided-buffer rings,
zero-copy, `DEFER_TASKRUN` and `SINGLE_ISSUER` all stay off; Task 44
evaluates them with measurements. The ring is created and the thread
started at the first asynchronous request of the process, not at startup
(a process with no asynchronous I/O pays nothing, as the timer scheduler,
D253); that one `io_uring_setup` and thread spawn run under the NT-layer
lock, the only host work this entry puts there. Creation probes the five
opcodes of Task 02 (`READ`, `WRITE`, `POLL_ADD`, `TIMEOUT`,
`ASYNC_CANCEL`); a missing one fails creation.

**Owned command queue and backpressure.** The NT layer and the runtime
hand the reactor commands (submit a job, cancel a ticket, add or remove a
poll, stop) through one bounded queue (a mutex-protected deque taken only
for a push or a swap, never across a system call), then write the
reactor's eventfd, which a `POLL_ADD` in the ring watches. Its capacity is
the registry's request bound twice (a job and a cancel per request, D255:
4096 and 4096) plus 1024 polls; a push past it fails and the request fails
before it begins (below). Commands the ring has no room for wait in the
reactor's own FIFO backlog, bounded by the same numbers; no allocation
grows with the number of outstanding requests beyond them, and no host
thread is made per request.

**`user_data`.** Bits 63..56 the kind (1 data, 2 cancel, 3 poll, 4 wake,
5 poll removal), bits 55..32 the request's registry slot, bits 31..0 its
generation (`pending::RequestId::to_raw`). A request's data operation and
its cancel operation share the request's id and differ by kind, so the
cancel has its own identity and its completion never ends the request
(D255). A poll's key uses the same layout with the reactor's poll slot and
generation. A completion whose id is no longer held by the reactor is
dropped as stale (debug-counted, never published).

**Completions.** Per data completion `res`:

- `res > 0`: the bytes are added. A regular file's read or write is
  resubmitted for the rest at the next offset until it is whole, a read
  reaches the end of the file (`res == 0`) or a cancel is outstanding;
  Windows completes a file read whole or up to the end of the file, and a
  write whole. A stream (pipe, socket, character device: `fstat` on the
  reactor thread) read completes with what one read returned, as a pipe
  read on Windows does; a stream write continues until whole.
- `res == 0`: a read is at the end of the file: `STATUS_END_OF_FILE` with
  no bytes (D45), or `STATUS_SUCCESS` with the bytes already read. A write
  that writes nothing is retried, at most 8 times, then
  `STATUS_IO_DEVICE_ERROR`.
- `-EINTR`: resubmitted, at most 8 times in a row, then
  `STATUS_IO_DEVICE_ERROR`. `-EAGAIN`: a `POLL_ADD` for the direction is
  submitted first and the operation resubmitted when it fires (a
  non-blocking descriptor never spins).
- `-ECANCELED` (or `-EINTR` after a cancel): `STATUS_CANCELLED`, with the
  bytes already transferred if any (the IOSB then reports them).
- Other errors map as `files::io_status` does for the blocking executor:
  `EPIPE` `STATUS_PIPE_BROKEN`; `ENOSPC`, `EDQUOT`, `EFBIG`
  `STATUS_DISK_FULL`; `EACCES`, `EPERM` `STATUS_ACCESS_DENIED`; plus
  `EISDIR` `STATUS_INVALID_DEVICE_REQUEST`, `EBADF` `STATUS_INVALID_HANDLE`,
  `EIO` `STATUS_IO_DEVICE_ERROR`; anything else `STATUS_UNSUCCESSFUL`.

A zero-length request completes at once with `STATUS_SUCCESS` and 0
bytes, without an operation.

**Staging.** The `Ring` holds a request's staging `Vec` and an `Arc` of its
file object from the push of its first operation to the completion of its
last; the reactor hands the staging back to the registry only with the
request's one terminal completion (D255), after which publication copies a
read's bytes out under the NT-layer lock. A cancel operation holds no
buffer. An operation still in the ring when the ring is dropped has its
buffer and descriptor leaked on purpose (the kernel may still write the
buffer after the ring's descriptor closes), and its request is completed
as failed without its staging.

**Submission and ring failure.** `io_uring_enter` is called with the
SQEs pushed; fewer consumed than pushed (a partial submission) leaves the
rest in the SQ for the next call. `EINTR` retries; `EAGAIN` and `EBUSY`
drain the CQ and retry after waiting for at least one completion. A
submission-queue entry the kernel refuses comes back as a completion with
its error and is handled as above. Any other `io_uring_enter` error, or a
CQE the reactor cannot match to a kind, fails the ring: the reactor stops
taking commands, tries `ASYNC_CANCEL` on everything in the ring, waits at
most one second for those completions, then completes every request it
still holds (in the ring or in the backlog) with `STATUS_IO_DEVICE_ERROR`
(a pended request's IOSB, event and APC are published, D255, so no guest
waiter is left waiting), answers every outstanding cancel ticket
`found = false`, ends every poll with an error, and records the reason.
Later requests fail before they begin.

**Shutdown.** The reactor stops when its runtime handle is dropped or
the gateway is gone: it cancels everything in the ring, waits at most one
second, and completes what remains as on a failure. After the process's
exit commits, the registry is closed (D255): completions retire with no
guest copy and no notification. Nothing waits without a bound for the
reactor: a stop never blocks the stopping thread more than that second
plus the join.

**Polls.** `Reactor::poll(fd, events, sink)` arms a one-shot `POLL_ADD` on
a descriptor the runtime owns (an `Arc` of it is kept until the poll's
completion) and calls `sink(revents or -errno)` on the reactor thread,
without the NT-layer lock; `remove` cancels it (`POLL_REMOVE` is not a
required opcode, so `ASYNC_CANCEL` by the poll's key). This is the path
for timerfd, eventfd, inotify (Task 16) and pidfd (Task 14) readiness. It
never takes SDL's Wayland descriptor: only descriptors the runtime created
are accepted, and the platform crate never hands one over. The waitable-
timer scheduler keeps its own `poll` loop (D253, D254): it starts only at
the first `NtSetTimer` and moving it here would start the ring in every
timer-only process; Task 44 may measure and merge them.

**Disabled ring.** With `MINWINE_IO_URING=off` in the environment, or
when the ring cannot be created (`io_uring_setup` refused, the
`kernel.io_uring_disabled` sysctl, a missing opcode), the executor is
unavailable: an asynchronous read or write fails before it begins with
`STATUS_NOT_SUPPORTED` (nothing reset, no request recorded), and the
first such call logs the reason once through `MinwineLog` (`minwine[guest]:
...`), on the calling thread after its gateway call returns. There is no
silent fallback to the blocking executor for an asynchronous file object:
blocking a thread on a pipe read that Windows would have pended is a
behaviour change, not a degradation. A synchronous file object never uses
the reactor and is unaffected. `minwine doctor` already reports the
capability (`io_uring.setup`, Task 02).

**Which requests use it.** A read or write of a file object opened
without `FILE_SYNCHRONOUS_IO_*` (Task 11 opens these; none can be opened
before it) on a host file. The blocking executor still runs: every
synchronous file object, the standard streams and the null device, and an
asynchronous request the reactor cannot express without the NT-layer
lock's file state: `FILE_WRITE_TO_END_OF_FILE` or an append-only handle
(the end of the file must be chosen with the other writers, D95's
per-file serialization), or any byte-range lock held in the process
(`check_locks` reads the lock table and the inode). Those complete before
the call returns, which Windows allows for an asynchronous file object
(D255's "immediate success" row). The reactor itself never takes the
NT-layer lock while it holds the queue lock, and the NT layer only pushes
to the queue (no wait) under its lock: no lock order is reversed (D95,
D243).

**What Windows does not settle.** That a file read or write on an
asynchronous handle completes whole or up to the end of the file (the
pages read say so only for synchronous reads; minwine resubmits); the
status of a write the host could not finish (`STATUS_IO_DEVICE_ERROR`);
that a failed reactor reports `STATUS_IO_DEVICE_ERROR`; the
`STATUS_NOT_SUPPORTED` of a disabled ring. None is observed natively.

**Rules out.** A host thread per request; the kernel writing a freed
buffer; a CQE overflow; an SQE or CQE address reaching the guest; SDL's
Wayland descriptor on the ring; a fast path on by default.

Evidence: the Task 10 execution record in `docs/m9-implementation-tasks.md`;
D218 (the opcodes), D226/D227 (the probes), D255.
