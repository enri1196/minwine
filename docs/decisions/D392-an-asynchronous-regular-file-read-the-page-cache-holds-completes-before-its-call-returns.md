# D392. An asynchronous regular-file read the page cache holds completes before its call returns

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** D985
- **Superseded by:** —

A read of an asynchronous file object that is a regular file, with an
explicit offset and a non-zero length, and that D257 would give to the
reactor, is first tried on the calling thread without waiting:
`preadv2(RWF_NOWAIT)` outside the NT-layer lock. When the page cache holds
its bytes (all of them, or all up to the end of the file), the request
completes before the call returns, as an immediate request: the call
returns `STATUS_SUCCESS`, and D255's publication writes the data and the
`IO_STATUS_BLOCK`, sets the event and the file object's event, and queues
the APC or posts the completion packet (none for
`FILE_SKIP_COMPLETION_PORT_ON_SUCCESS`, D267). Anything else goes to the
reactor exactly as before and the call returns `STATUS_PENDING`: nothing
cached, a partly cached range, the end of the file at the offset, a
filesystem that cannot read without waiting (`EOPNOTSUPP`), or an error,
which the reactor then reports. Writes, zero-length reads, pipes and
directories are unchanged. The user asked for the change on 2026-11-20.

**Windows.** NTFS completes a read the system cache can serve
synchronously, also on a handle opened for overlapped I/O ("Asynchronous
disk I/O appears as synchronous on Windows", Microsoft Learn), and
`ReadFile` then returns TRUE. D260 already allows either outcome
("Windows allows either") and minwine already completes some asynchronous
requests at once (D260 rule 2, D264, D282), so programs that use overlapped
I/O correctly handle it. A request that completes at once with success
still posts its completion packet unless the handle skips it, as on
Windows.

**How.** In `files::prepare_data`, under the NT-layer lock, the read is
prepared (cancellable), held by its caller (`Requests::hold`, new) and
submitted, so its events are reset before it begins, as for any request.
`IoOp::run_with`, outside the lock, runs `Work::Try`
(`files::try_cached_read`): the non-blocking read, plus, for a short
count, a second non-blocking read of one byte that must return 0 (the end
of the file) for the short count to stand. A completion goes back as
`Unblocked::Io`, which the gateway publishes as an immediate request. A
read the cache cannot answer goes through the D361 hand-off channel with
`HandOff::asynchronous`: under the lock, `Requests::release` (new) lets it
go, the reactor gets it and it pends (`IoWait::Pended`, and the call
returns `STATUS_PENDING`). The file's I/O mutex is not taken, as the
reactor does not take it for an explicit-offset read (D257).

**Cancellation.** A cancel (`NtCancelIoFile[Ex]`, the last close, a
thread's end) that arrives while the caller holds the request is deferred
(`CancelOutcome::Deferred`, D361's `Cancel::Early`). If the try then
completes the read, the read stands, as `CancelIoEx` allows ("the
operation may still complete normally"). If it would block, the release
ends it `STATUS_CANCELLED` without reaching the reactor, as an immediate
request. A try never waits, so the hold is short.

**Measured** (4-vCPU cloud VM, Arch container, Wine 11.22-1; 15 rounds,
variants rotated per round; master 3224324 against this change;
`docs/m9-evidence/overlapped-cached-read-arch-vm/`):

| workload | master: median (p10) | this change: median (p10) | Wine 11.22 |
|---|---:|---:|---:|
| `iocp-read`, µs | 35.84 (34.01) | **2.40** (1.93) | 58.77 |
| `file-read-write` (control, pinned), ns | 1,409 (1,299) | 1,473 (1,291) | — |
| `file-open-read-close` (control, pinned), µs | 8.47 (8.14) | 9.01 (8.20) | — |

One run's host calls fell from 161,713 to 20,967: per read, three
`io_uring_enter`, two `futex`, an eventfd read and write and a `statx`
became one `preadv2`. On the reference PC, `iocp-read` was 2.83 µs before
this change (`bench-results`, rev 58093736ac58); D360's microbenchmark
there measured a non-blocking 4 KiB read at 142 ns against 3,300 ns
through the reactor (btrfs). It has not been measured there after the
change.

**Consequences.**

- An overlapped read of cached data now returns `TRUE` from `ReadFile`
  (and `STATUS_SUCCESS` from `NtReadFile`) where it returned
  `ERROR_IO_PENDING`; the completion packet, the event and the APC come
  as before, just earlier. A program that requires `ERROR_IO_PENDING`
  is wrong on Windows too.
- A read the cache holds only in part, or not at all, is unchanged; so
  is the end of a file at the read's offset (it still pends and completes
  `STATUS_END_OF_FILE` from the reactor). A read that crosses the end of
  the file completes at once with the bytes there are, as the reactor
  would have completed it.
- The NT-layer tests that drive a fake executor now read past the end of
  their file, where the try finds nothing. The runtime's tests of the real
  reactor, whose reads must reach it with data, turn the try off with
  `NtLayer::set_try_cached_reads(false)` (on by default; nothing else
  calls it). New tests cover the immediate completion, the packet,
  skip-on-success, the end of the file, the deferred cancel, and the try
  in front of the real reactor.

**D257 and D360.** This amends D257: an eligible asynchronous read no
longer goes to the reactor first. D360 rules out "an `RWF_NOWAIT` try then
the reactor for regular files" for *synchronous* transfers, which D312
already runs on the calling thread without the reactor; the try there would
only add a call. Its own measurement is the reason for this entry: for
reads, the try is "free for btrfs reads" (D360), and an asynchronous read
would otherwise pay the reactor's round trip.

**Rules out.** Trying writes the same way: D360 measured that buffered
writes on btrfs and anything on tmpfs fall back. Completing a partly
cached read with its cached prefix: Windows returns fewer bytes than asked
only at the end of the file. Taking the file's I/O mutex for the try: it
can be held by a long synchronous operation, and an asynchronous call must
not wait for it.

Rests on D255, D257, D260, D264, D267, D360, D361.
