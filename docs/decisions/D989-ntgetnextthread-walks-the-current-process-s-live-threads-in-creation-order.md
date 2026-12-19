# D989. NtGetNextThread walks the current process's live threads in creation order

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's ntdll exports `NtGetNextThread` and `ZwGetNextThread`. The call
is syscall 192, a `Broker` call that the NT layer handles
(`crates/nt-layer/src/threads.rs` `get_next`).

- **What it returns.** A NULL start thread gives the process's first live
  thread. Any other start gives the next live thread created after it.
  Threads are kept by thread id, and ids rise with creation, so the main
  thread comes first.
- **The end.** After the last thread, the call returns
  `STATUS_NO_MORE_ENTRIES` (0x8000001A) and writes no handle.
- **The handle** has the access asked for, mapped and with the implied
  rights of `NtOpenThread`. `OBJ_INHERIT` in `HandleAttributes` makes it
  inheritable.
- **Limits.** The process must be the current one. A child process's
  handle is `STATUS_NOT_SUPPORTED`.

## Why

The PS PC SDK packer calls `NtGetNextThread(-1, NULL, 0x802, 0, 0, &h)`
through a raw `syscall` (runs am95 to am97 under minwine, D986).

## Observed on Windows 26100

Native run 50495258775 of `m11_pspc_ntcalls_probe`
(`docs/m11-evidence/pspc-ntcalls/run-50495258775/`) showed these results:

- the first thread is the main thread; the walk sees the main thread
  before a second thread, and ends with `STATUS_NO_MORE_ENTRIES`;
- `Flags` 1 (phnt's reverse flag) and `Flags` 2 are both
  `STATUS_INVALID_PARAMETER`;
- a thread handle as the process is `STATUS_OBJECT_TYPE_MISMATCH`;
- a NULL output is `STATUS_ACCESS_VIOLATION`;
- access 0 is `STATUS_NO_MORE_ENTRIES`, with the output left NULL;
- `OBJ_INHERIT` succeeds;
- -2, the current thread's pseudo-handle, works as the start thread.

## Inferred, not observed

- Every nonzero `Flags` value is refused, not only 1 and 2.
- An unknown handle attribute is `STATUS_INVALID_PARAMETER`.
- The process handle needs `PROCESS_QUERY_INFORMATION`.
- Why access 0 ends the walk: perhaps Windows skips the threads it cannot
  open with that access. minwine gives the result without modelling a
  cause.
- The order is creation order for threads that exit and are replaced
  during a walk.
