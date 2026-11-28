# D262. M9 Task 11: a diagnostic hold on reactor requests, host-environment and stderr case keys, and the native overlapped fixture

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D521
- **Superseded by:** —

**Context.** Task 11 must test pending requests from a guest program
without timing luck, and run the disabled-ring diagnostic end to end (D259).
A guest program has no pipe before Task 15: the vfs refuses FIFOs and
minwine exports no `CreatePipe`/`CreateNamedPipe`. The reactor completes a
regular-file request in microseconds, so a guest cannot keep one pending
long enough to cancel it, to see `ERROR_IO_INCOMPLETE`, or to prove that no
write reaches a wrapper's frame after it returned. The conformance runner
cannot set minwine's host environment or look at minwine's own stderr lines
(it strips `minwine:` and `minwine[guest]:` lines before comparing).

**Decision.**

1. *`MINWINE_IO_URING_HOLD_MS`.* When set to a whole number from 1 to
   60000 in minwine's host environment, the reactor keeps each data request
   in its own backlog for that many milliseconds before its first operation
   reaches the ring; any other value is ignored. The hold is FIFO and timed
   on the reactor thread (its ring wait is bounded by the next release). A
   cancel of a held request ends it at once with `STATUS_CANCELLED` and no
   kernel operation (`found = true`), as a cancel in the backlog does
   (D257); a stop or failure ends held requests cancelled. Read once when
   the reactor is made. It is a diagnostic: it changes timing, never an
   outcome a program may rely on (Windows may pend any asynchronous
   request), and production runs leave it unset.
2. *Case keys.* `host-env = NAME=VALUE` (repeatable) sets a variable in
   minwine's host environment for that case; `stderr-has = TEXT`
   (repeatable) requires a line of minwine's raw stderr that starts with
   `TEXT`. A case with either key may not list the `native-windows` profile
   (neither has a meaning on Windows).
3. *Cases.* `m9_uring` (no-display and native-windows; no evidence yet):
   the shared overlapped contract, which accepts an immediate or a pending
   completion wherever Windows allows both. `m9_uring_held` (no-display,
   `host-env = MINWINE_IO_URING_HOLD_MS=...`): forced pending, cancellation,
   frame, close, unmap and thread-exit checks of minwine's rules.
   `m9_uring_disabled` (no-display, `host-env = MINWINE_IO_URING=off`,
   `stderr-has = minwine[guest]: io_uring is disabled`): the disabled-ring
   diagnostic end to end. The guest pipe traffic of the `m9_uring_*` family
   (D259) needs a guest pipe and stays open until Task 15.
4. *Native fixture.* `m9_overlapped_native` (native-windows only; it imports
   `CreateNamedPipeW`, which minwine does not export) uses an overlapped named
   pipe to keep requests pending and records, as `observe` lines, what the
   documentation does not settle: D258's thread-exit rule (a thread issues an
   overlapped pipe read and exits; is the request cancelled?), the file
   object's event at creation and after an immediate error (D260 item 3),
   a zero-length file read on an overlapped handle (D260 item 2), a NULL
   `OVERLAPPED` on an overlapped file handle, `Offset` after a synchronous
   handle's overlapped read (D260 item 9), the close of a handle with a
   pending read, `CancelIo` on another thread's request (documented, checked)
   and whether `CancelIo` has completed the request when it returns (D261).
   It asserts only documented behaviour. Its `case.txt` gets
   `windows-evidence` only once a recorded run exists; until then no native
   claim is made.

**Rules out.** A guest-visible pipe or FIFO before Task 15; a hold that
changes a request's outcome; native claims without a recorded run.

Evidence: the Task 11 execution record; D257, D258, D259.
