# D116. How the D114 gaps are implemented, and what is still missing (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Proposed with the Task 19 work on 2026-10-28; the user can overturn it.

- **`ReadFileEx`, `WriteFileEx`: not implemented.** The runtime has no APC
  path: `NtReadFile`/`NtWriteFile` reject an event or an APC routine, alertable
  waits are never alerted (D74), and there is no `NtQueueApcThread`,
  `NtTestAlert` or `KiUserApcDispatcher`. Building APC delivery is the plan's
  M9 work (§5), so both stay `stub` until the user decides where it goes.
- **`CancelIoEx` over a new broker call, `NtCancelIoFileEx` (number 75).**
  Every NT-layer request completes in the call that issued it, so nothing is
  ever pending: a file, directory, std stream or `NUL` answers
  `STATUS_NOT_FOUND` (`ERROR_NOT_FOUND`), as Windows does with nothing
  pending; the oracle agrees (`m8b_k32`). Any other object is `STATUS_OBJECT_TYPE_MISMATCH`
  (`ERROR_INVALID_HANDLE`), as Windows references the handle as a file object;
  the pinned Wine answers `ERROR_NOT_FOUND` there, so that part is in the
  self-checking case `m8b_selfcheck` (D49). Known gap, recorded as `partial`:
  Windows also cancels a synchronous request another thread is blocked in (a
  pipe read); that is not done. Real cancellation comes with overlapped I/O.
- **`FindFirstStreamW`, `FindNextStreamW` over `FileStreamInformation`.**
  The virtual FS has no alternate data streams (a `:` in a name is invalid),
  so a file has exactly its unnamed stream `::$DATA` with the file's size, and
  a directory has none (`ERROR_HANDLE_EOF`), as NTFS answers for a directory
  without named streams. The class takes at least 32 bytes
  (`sizeof(FILE_STREAM_INFORMATION)`), and an entry that does not fit ends the
  answer with `STATUS_BUFFER_OVERFLOW`. The pinned Wine has no
  `FileStreamInformation`, so the checks are in `m8b_selfcheck`.
- **`AddDllDirectory` fails closed.** The loader's search list is fixed (the
  application directory, then System32) with no user directories. A path
  that is not absolute is `ERROR_INVALID_PARAMETER` (checked against the
  oracle); an absolute or rooted one fails with `ERROR_CALL_NOT_IMPLEMENTED`
  and the function is `partial`, as D114 says.
