# D264. M9 Task 11: a zero-length asynchronous read pends, a zero-length write completes at once (amends D260)

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D284
- **Superseded by:** —

**The reason: a native Windows run.** The Task 11 fixtures `m9_uring` and
`m9_overlapped_native`, built from `9ba7b2d`, ran in the manual workflow
`m9-overlapped-windows` (GitHub Actions run 43083202578) on Windows Server
2025 Datacenter 24H2, build 10.0.26100.33674, in the runner's temporary
directory (`RUNNER_TEMP`; its file system, NTFS on these runners, was not
captured by the run). A zero-length `ReadFile` with an `OVERLAPPED` on a
handle opened with `FILE_FLAG_OVERLAPPED` returned FALSE with
`ERROR_IO_PENDING` (`m9_uring`: `observe zero-read-pended 1`;
`m9_overlapped_native`: `observe zero-read 998`), and
`GetOverlappedResult(TRUE)` then gave TRUE with a count of 0
(`zero-result 0`, `zero-count 0`). A zero-length `WriteFile` on the same
kind of handle completed before the call returned (`m9_uring`:
`observe zero-write-pended 0`). D260 item 2 said both complete before their
call returns and that which result NTFS gives was unverified. D244 makes
the native result authoritative.

**Decision.** This replaces D260 item 2; the rest of D260 stands.

1. *Read.* A zero-length `NtReadFile` of an asynchronous file object is a
   read like any other: when D257 gives reads of that file object to the
   reactor (an explicit offset, no byte-range lock in the process), the call
   resets the events, returns `STATUS_PENDING` (so `ReadFile` returns FALSE
   with `ERROR_IO_PENDING`), and the reactor completes the request after the
   call returned with `STATUS_SUCCESS` and 0 bytes, without a ring operation
   (D257's zero-length rule). Publication follows D255 and D263: no data,
   the `IO_STATUS_BLOCK` (Information, then Status), the event, the APC on
   the initiating thread. The cases D257 keeps on the blocking executor
   still complete before the call returns.
2. *Write.* A zero-length `NtWriteFile` of an asynchronous file object
   still completes before its call returns on the blocking executor
   (`STATUS_SUCCESS`, 0 bytes, the event set, the APC queued), so
   `WriteFile` returns TRUE.
3. *Synchronous file objects* are unchanged: a zero-length read or write
   completes before the call returns (D255).
4. *Consequences.* With the ring disabled (`MINWINE_IO_URING=off`) or
   failed, a zero-length asynchronous read is refused before anything
   happens, as every reactor request is (D257: `STATUS_NOT_SUPPORTED` or
   `STATUS_IO_DEVICE_ERROR`); a zero-length write still succeeds. The
   diagnostic hold (D262) applies to data requests of nonzero length only,
   so a zero-length read is not held: it pends and completes at once on the
   reactor thread.

**Unverified natively.** The run read at offset 10 of a 4,096-byte file and
wrote at offset 3; a zero-length read at or past the end of the file was not
observed. minwine completes it with `STATUS_SUCCESS` and 0 bytes at any
offset, as the blocking executor did before.

**Not decided here.** The same run also disagrees with D260 item 3: a fresh
overlapped file handle was signalled (`fresh-file-signalled 1`,
`fresh-handle-signalled 1`), and after a request with its own event
completed the file handle was not signalled (`zero-file-signalled 0`,
`eof-file-signalled 0`). Those need their own decision.

Evidence: run 43083202578's artifacts (`docs/m9-evidence/task11-r1-windows/`
once copied there; `target/m9/task-11/native/`); the Task 11 execution
record in `docs/m9-implementation-tasks.md`; D244, D255, D257, D260, D262,
D263.
