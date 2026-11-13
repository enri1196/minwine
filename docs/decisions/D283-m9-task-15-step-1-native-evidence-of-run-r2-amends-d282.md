# D283. M9 Task 15 step 1: native evidence of run r2 (amends D282)

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D284
- **Superseded by:** —

**Decision.** The native run r2 (`43420856967`, windows-2025, Windows Server
2025 Datacenter 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`,
built from `892419c`; evidence `docs/m9-evidence/task15-s1-r2-windows/`)
answers the cells D282 left as defaults and corrects two of its readings. The
rules below replace D282's where they differ; the rest of D282 stands.

## Corrections of D282's reading of run r1

1. The probe's "class11-internal" line was class 11, `FileLinkInformation`
   (a set-only class), not `FileInternalInformation` (class 6). On a pipe end
   class 11 is `STATUS_INVALID_INFO_CLASS` (r1 and r2). Class 6 succeeds with
   an 8-byte id, one value for both ends of an instance (r2: 493, 507, 515 for
   three instances): minwine answers a per-instance id from a process-wide
   counter (an inherited end gets a new one in the child, a recorded
   difference).
2. Quotas. `CreatePipe` turns `nSize` 0 into 4096 (r1); `NtCreateNamedPipeFile`
   itself keeps a zero quota as zero (r2: an instance created with quotas 0
   reports inbound and outbound 0 and an allocation size of 0), and such a pipe
   buffers nothing: a write waits for a read. So the NT layer reports the
   quota as asked, 0 included, and kernelbase substitutes 4096. A Linux pipe
   cannot buffer nothing: its buffer stays at least one page, so on minwine a
   write into a zero-quota pipe completes into that buffer instead of waiting
   for a reader (a recorded difference; nonblocking writes, which check the
   quota, write nothing into it).

## Defaults D282 marked and r2 settled

- `NtCreateNamedPipeFile`: a NULL `DefaultTimeout` is `STATUS_INVALID_PARAMETER`;
  `ShareAccess` 0 is `STATUS_INVALID_PARAMETER`; `FILE_OPEN_IF` creates an
  anonymous instance like `FILE_CREATE` (`FILE_CREATED`); `FILE_OPEN` is
  `STATUS_OBJECT_NAME_NOT_FOUND`; the absolute path `\Device\NamedPipe\`
  with no root handle is `STATUS_OBJECT_NAME_INVALID`; `FILE_DIRECTORY_FILE`,
  `FILE_DELETE_ON_CLOSE` and message read mode on a byte-type pipe are
  `STATUS_INVALID_PARAMETER` (as D282). Windows accepts a message-type or
  duplex anonymous instance and even type 2; minwine keeps
  `STATUS_NOT_SUPPORTED` for message type and duplex until step 2, and
  `STATUS_INVALID_PARAMETER` for type 2 (recorded differences).
- A server end whose client has not opened yet reports `NamedPipeState` 2
  (`FILE_PIPE_LISTENING_STATE`).
- `FSCTL_PIPE_PEEK` with an output shorter than 16 bytes is
  `STATUS_INVALID_PARAMETER` (D282's default said `STATUS_BUFFER_TOO_SMALL`);
  exactly 16 with data queued is `STATUS_BUFFER_OVERFLOW`, `Information` 16.
- A nonblocking write that does not fit in the free quota writes nothing and
  succeeds with 0, and one that fits is written whole (r2: 4,090 bytes with
  4,080 free gave 0; 4,080 then gave 4,080). `FileStandardInformation`'s end of
  file is the read end's queued bytes (5 with 5 queued; 0 on the write end).
- `PIPE_NOWAIT` on an asynchronous end: an overlapped read of nothing fails at
  once with `ERROR_NO_DATA` (as D282 decided).

## Asynchronous ends: what completes at once

- A read of an asynchronous end with no writer and nothing queued fails at
  once, not pending: `NtReadFile` returns `STATUS_PIPE_BROKEN` with the IOSB
  not written, and an overlapped `ReadFile` fails with `ERROR_BROKEN_PIPE`.
  A write with no reader fails at once with `STATUS_PIPE_CLOSING`. minwine
  checks the other end before handing a pipe request to the reactor.
- A write already pending when the reader closes completes with
  `STATUS_PIPE_BROKEN` (`ERROR_BROKEN_PIPE`, 109), not `STATUS_PIPE_CLOSING`:
  so an `EPIPE` of a request that had begun is `STATUS_PIPE_BROKEN`, and only
  the check before a write begins gives `STATUS_PIPE_CLOSING`.
- A zero-length read of an empty asynchronous pipe pends (r2: still pending
  after 200 ms, then cancelled). minwine's reactor completes a zero-length
  request at once (D257); that difference stays recorded until a program needs
  it.

## The fixtures in r2

`m9_childpipe` printed `m9 childpipe: pass` with exit 0 (all four families,
including the 1,000 rounds). `m9_uring_pipe` hung and was killed after 300 s
with no output: its pipes used quota 0, which on Windows buffers nothing, so
its first family's write with no pending read waited for ever. The fixture
now uses 4,096-byte quotas; its native run is still to do, and r2 is not named
as passing for it.
