# D1261. M11: pipe attributes are kept, and waits, path flags and heap lists answer as a native run shows (amends D1120, D1121, D1122, D1158)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `SetNamedPipeAttribute` keeps what a program sets, for the pipe, the connection
and the handle, and `GetNamedPipeAttribute` gives it back. The two path flags fail for
every path, a wait on NULL or a pseudo handle is refused, and `Heap32First` of an identifier
that is no heap leaves the last error alone. The evidence is `m11_wow64_k32_files_probe` of
run 51756426351 (`docs/m11-evidence/wow64-games/run-51756426351`). The 64-bit probe of run
51620172278 ended before its lines on waits, pipes and heaps.

## What the run shows

| call | before | the run, and now minwine |
|---|---|---|
| `CreateFile3`, redirects disallowed, a path without a link | the file opens | 160, against Learn |
| `CreateDirectory2`, redirects disallowed, with `SYNCHRONIZE` | the directory is made | 87, against Learn |
| `CreateDirectory2`, an undefined flag | 87 | ignored |
| `RegisterWaitForSingleObject` of NULL and of `GetCurrentProcess()` | registered, or the exception | 87 |
| `SetNamedPipeAttribute` with a name of the program's own | 5 or 50 | success |
| `GetNamedPipeAttribute(Pipe, "ServerProcessId")` | 1168 | the server's id |
| `Heap32First` of an identifier that is no heap | 18 | FALSE, the last error left alone |

## What is inferred

- Every path fails with the disallowing flag. The run asked with relative paths of files that
  are there, and through a link.
- The current thread's pseudo handle is refused like the process's.
- An attribute belongs to one end of the pipe and to its kind; the connection's go when the
  client is disconnected; the system's names cannot be set; `ServerSessionId` is there beside
  `ServerProcessId`; an empty value keeps D1121's answers.
- `RemoveDirectory2` still refuses an undefined flag.

## Set aside

`CreateSymbolicLink` succeeds on the runner (D1158), string table 1 of `shell32.dll`, and
`Beep` without an audio device (2).

## Not observed

No block of the probe's heap started at the address the probe looked for, so the lines on a
block's flags, size and handle are missing. The probe now describes the blocks around its
allocations, and asks about paths, pipe attributes and the thread's pseudo handle what is
inferred above.

Cases `m11_k32_files2`, `m11_k32_misc`, their `m11_wow64_` twins and `m9_npipe_id`.
