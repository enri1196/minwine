# D328. M9 Task 14 follow-up: a child's standard handles as Windows gives them (amends D271, D278, D280)

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `CreateProcess` gives a child the standard handles Windows
Server 2025 gives it, measured by probe run 43875426758
(`tests/guest-progs/m9_stdinherit_probe.c`, evidence
`docs/m9-evidence/task14-stdinherit-probe-r1-windows/`; windows-2025, build
10.0.26100.33674, from 68986bc). The rules:

| `STARTF_USESTDHANDLES` | creation | `bInheritHandles` | the child's handle |
|---|---|---|---|
| set | any | TRUE | `STARTUPINFO`'s value as it is |
| set | any | FALSE | NULL |
| clear | `DETACHED_PROCESS` | any | NULL |
| clear | `CREATE_NEW_CONSOLE` or `CREATE_NO_WINDOW` | any | the new console's handles (Task 40) |
| clear | otherwise | TRUE | the creator's current handle (after any `SetStdHandle`) as it is |
| clear | otherwise | FALSE | a duplicate of the creator's current handle at another value, inheritable |

A value "as it is" works in the child only when the handle is inherited; a
handle that is not inheritable (or not in a handle-list attribute) leaves the
child a value that names nothing (`GetFileType` fails with
`ERROR_INVALID_HANDLE`), as on Windows. NULL stays NULL in every row.
`DETACHED_PROCESS` does not change the `STARTF_USESTDHANDLES` rows.

- **kernelbase** sends the runtime `STARTUPINFO`'s handles with
  `STARTF_USESTDHANDLES`, else the creator's current ones (its process
  parameters' values, which `GetStdHandle` returns). The request block's
  layout is unchanged; its standard handle field (0x48) now means that.
- **The runtime** applies the table (`runtime::launch::std_plan`). A
  duplicate is exported as an extra inheritable record at the lowest value no
  inherited record uses (`NtLayer::export_inheritable`'s `duplicates`); a
  handle that names nothing, or an object that cannot cross (a process,
  thread, key or the pipe root), gives the child NULL.
- **The bootstrap** (D271's tag 7) carries, per handle, a kind `u32` (0 NULL,
  1 a value, 2 a host stream), a reserved `u32` 0 and the value `u64` (0
  unless the kind is 1). A value need not name an inherited record. The
  protocol and metadata version is 2; version 1 is refused.
- **A process's own standard handles are inheritable**, the top-level
  process's host streams and a child's host streams alike: the probe's own
  handles were (a child created with inheritance used them), as a process's
  are when a shell or `Start-Process` redirects them.
- **A new console** (`CREATE_NEW_CONSOLE`, `CREATE_NO_WINDOW`) gives the
  child the host streams, logged, until the console object (Task 40).
  `DETACHED_PROCESS` now gives NULL handles, as on Windows, with no log line.

**Context.** Task 22 found a grandchild writing to the top-level host stream
instead of its parent's pipe: without `STARTF_USESTDHANDLES` the runtime never
looked at the creator's handles and gave every such child its host streams.
D278 recorded that as a difference and said Windows gives such a child "an
invalid or NULL value"; the probe shows Windows passes the creator's handles,
and duplicates them when nothing is inherited. Task 22's native shell probe
(r2) had shown the same: its children, created without
`STARTF_USESTDHANDLES`, wrote into the probe's redirected output.

**Consequences.**
- `conformance:m9_stdinherit` checks every row but the console ones
  (`tests/guest-progs/m9_stdinherit.c`, self-checking), and the grandchild
  case that was broken.
- A duplicate's value is chosen from the low values the child has free; on
  Windows it was a value other than the creator's, here it can coincide with
  the creator's value (both are 4, 8 and 12 for the host streams). Nothing
  should depend on either.
- A child created with a new console writes to the host streams until Task
  40 (types differ: Windows reports a console, `FILE_TYPE_CHAR`).
- An exported standard handle whose object cannot be transferred for a file
  reason (a completion-port association, delete-on-close, a named server end)
  still ends the export with `STATUS_NOT_SUPPORTED`, as for inherited
  handles (D271).
- Unmeasured: a GUI-subsystem child (the probe's children are console
  programs); the table is applied to every image.

**Rules out.** Keeping the host streams for every child without
`STARTF_USESTDHANDLES` (what D278 did), and substituting the host stream for
a `STARTUPINFO` handle that is not inherited (Windows passes the value).
