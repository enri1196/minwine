# D269. M9 Task 12: native evidence: an associated file refuses an APC routine, and a synchronous file refuses a port (amends D267)

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Evidence.** The first native run of `m9_iocp` (manual workflow
`m9-iocp-windows`, run `43280357791`, built from `b6b9dca`, Windows Server
2025 Datacenter 10.0.26100.33674, 2 processors) passes every check (`m9 iocp:
pass`, exit 0). Its `observe` lines decide five items D267 left unverified
(`docs/m9-evidence/task12-r1-windows/m9_iocp-stdout.txt`):

| D267 item | Observation | Native | minwine before |
| --- | --- | --- | --- |
| 5 | `ReadFileEx` on an associated handle | FALSE, `ERROR_INVALID_PARAMETER` (87), no routine, no packet | TRUE, routine run, no packet |
| 3 | `CreateIoCompletionPort` on a synchronous handle | NULL, `ERROR_INVALID_PARAMETER` | the handle associated |
| 5 | `IO_STATUS_BLOCK` of a pended read after its event, before its packet is removed | written (`iosb-pending-before-dequeue 0`) | the same |
| 5 | `NtReadFile` with `ApcContext` NULL on an associated handle | `STATUS_PENDING`, no packet | the same |
| 2 | `WaitForSingleObject` on a port with a packet | `WAIT_OBJECT_0`, the packet still there; empty: `WAIT_TIMEOUT` | the same |
| 7 | an alertable `GetQueuedCompletionStatusEx` with an APC and a packet queued | the APC first: FALSE, the packet left | the same |
| 9 | `INVALID_HANDLE_VALUE` with an existing port; `GetQueuedCompletionStatusEx` with `ulCount` 0 | `ERROR_INVALID_PARAMETER` both | the same |

**Decision (amends D267 items 3 and 5).**

1. `NtReadFile`/`NtWriteFile` with an `ApcRoutine` on a file object that has a
   completion port fail with `STATUS_INVALID_PARAMETER` before anything happens
   (no request, no event reset, no APC, no packet). `ReadFileEx`/`WriteFileEx`
   then return FALSE with `ERROR_INVALID_PARAMETER`, as observed. (The
   documentation says only that such a handle "cannot be used" with them.)
2. `NtSetInformationFile(FileCompletionInformation)` on a synchronous file
   object (either `FILE_SYNCHRONOUS_IO_*` option) fails with
   `STATUS_INVALID_PARAMETER`; `CreateIoCompletionPort` then fails with
   `ERROR_INVALID_PARAMETER` (and closes a port it made), as observed.
   D267 item 5's sentence about a synchronous file object's packet no longer
   applies: no synchronous file object has a port.
3. The rest of D267 stands; the rows above that match are now native
   evidence for it (the IOSB at completion, not at removal, despite the I/O
   Completion Ports page; no packet for `ApcContext` NULL; a wait observes a
   port; queued APCs before packets; the two `ERROR_INVALID_PARAMETER`s).

The NT statuses behind the two Win32 errors are not observed (the fixture calls
kernel32); `STATUS_INVALID_PARAMETER` is the status whose Win32 error is the
one observed. `m9_iocp` turns these observations into checks; its next native
run confirms them.

Evidence: `docs/m9-evidence/task12-r1-windows/` (run `43280357791`);
D244, D255, D260, D267.
