# D999. An opt-in trace of every NT call through the gate

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

With the host variable `MINWINE_TRACE_CALLS=FILE`, `Runtime::dispatch`
records every call that reaches the gate (`crates/runtime/src/call_trace.rs`).
`FILE.<host pid>` gets one tab-separated line per call: sequence number
(taken at entry), milliseconds since the trace opened, host tid, guest tid,
the call's NT name (or `unknown#<n>(<hex>)` for a number outside the table,
which still answers `STATUS_NOT_IMPLEMENTED`), the information class for
the calls that take one, the result (`NTSTATUS` by name, `ExitProcess` or
`ExitThread`) and the elapsed microseconds. Guest `MinwineLog` lines are
interleaved as `<seq> log <text>`. `FILE.<host pid>.summary` is rewritten
atomically every second and when a call ends the process: counts per
(call, class, result) with the failing results first, the last 200 failing
calls in order, and the guest log lines. Unset or empty, the gate pays one
cached load per call.

Context: the user wants to see what Hogwarts Legacy (with Denuvo, which
stays) asks of the NT layer before it shows its error window, and implement
those calls. A debugger is no help under Denuvo; the gate sees every call.

Rules:
- A writer thread appends the raw lines at least every 250 ms; an exit of
  the process flushes at once. A run killed or stuck in an error window
  keeps everything but the last 250 ms.
- Memory and disk are bounded: at most 2,000,000 raw lines and 64 MiB held
  between flushes; past them calls are counted, not written.
- Information classes are taken from the already-copied record: slot 0 of
  `NtQuerySystemInformation`; slot 1 of `NtQuery/SetInformationProcess`,
  `NtQuery/SetInformationThread`, `NtQueryObject`, `NtQueryInformationToken`,
  `NtQueryKey`; slot 2 of `NtQueryVirtualMemory`, `NtQueryValueKey`; slot 4
  of `NtQuery/SetInformationFile`, `NtQueryVolumeInformationFile`.
- A raw `syscall` (D953) cannot be told apart cheaply: ntdll translates the
  Windows number to its `Zw*` export and calls the stub, which uses the
  gate, so it is traced as that call. A raw number with no export never
  reaches the host; ntdll's one-time log line about it (with the Windows
  number) is a `MinwineLog` call and lands in both files.

Ruled out: a trace inside the NT layer (it misses the `Local` calls); an
`eprintln!` stream (D66, D95); unbounded buffers.
