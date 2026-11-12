# D266. M9 Task 11 closes; the guest pipe traffic of the m9_uring family moves to Task 15

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

On 2026-11-12 the user decided that Task 11 closes now, with its open item
moved to Task 15 as a named follow-up. This is the same resolution as D256
(Task 09 item 3) and D259 (Task 10).

**Context.** Task 11's last open completion item is the guest `m9_uring_*`
family's pipe traffic (`docs/m9-implementation-tasks.md`, Task 11, item
"Inherited (D259)"). No guest-openable pipe exists before Task 15: the vfs
refuses FIFOs, and `CreatePipe` and `CreateNamedPipeW` are not exported.
Task 15 depends on Task 11 (`Dependencies: 11, 14`), so keeping Task 11 open
until Task 15 closes would make the two tasks wait on each other. Every other
Task 11 item is ticked and passed: the regular-file half of `m9_uring`
(`conformance:m9_uring`, `m9_uring_held`, `m9_uring_disabled` under minwine),
and the native Windows runs of `m9_uring` and `m9_overlapped_native`
(run `43274034727`, built from `b91ebec`, evidence in
`docs/m9-evidence/task11-r2-windows/`).

**Decision.**
- Task 11 is `[DONE]`. Its completion items are unchanged; the pipe item is
  not ticked and is not claimed.
- Task 15 inherits the pipe traffic of the `m9_uring_*` family: pipe reads and
  writes through asynchronous pipe file objects, the EOF and broken-pipe
  results, a pipe read pending until data, cancellation of a pending pipe
  read, and the 10,000-request stress over a pipe if the case has one. Task 15
  adds the `m9_uring` case rows for pipes (its `case.txt` and the fixture
  section for pipes) and its own native Windows run of them, as Task 11 did for
  regular files (D244).
- The reactor already handles pipe descriptors (Task 10: `pipe_reads_pend_until_data…`,
  `a_cancelled_pipe_read…`), so Task 15 provides the guest-openable pipe, not
  a new ring path.
- This decision does not change Task 15's own dependency on Task 14; Task 14
  is still `[TODO]`. Task 15 can start its pipe-object work on Task 11 alone,
  but it cannot close before Task 14 under the plan as written, unless the user
  decides otherwise.

**What is not claimed.** Any pipe behaviour under minwine or natively. Task 11
claims only the regular-file traffic, the disabled-ring diagnostic and its
native fixtures.

Evidence: `docs/m9-implementation-tasks.md`, Task 11 (the closure note) and
Task 15 (the inherited item); D244, D256, D259, D264, D265.
